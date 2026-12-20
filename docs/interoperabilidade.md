# Integração com a bancada

## Modbus TCP

Inicie uma simulação independente pela CLI. Cada cliente acessa a mesma planta do servidor. Por padrão a escuta ocorre em `127.0.0.1`, porta `5020`, somente leitura. O endereço e a porta são configuráveis com `--bind` e `--port`. O serviço usa TCP simples, sem autenticação. Use uma rede de laboratório para o CLP virtual.

O exemplo a seguir permite operar a partida por uma IHM. Funciona em PowerShell e bash.

```text
cargo run -p clp-cli -- serve examples/scenarios/motor.toml --write
```

1. Conecte-se a `127.0.0.1` na porta `5020`. O servidor multiplexa os identificadores de unidade na mesma simulação.
2. Com a função 05, escreva 1 no endereço 1000. Aguarde pelo menos um scan de 10 ms e volte o comando para 0.
3. Leia a bobina 0 pela função 01. O valor permanece 1 pelo selo.
4. Escreva 1 na bobina 1001 e solte após um scan. A bobina 0 deve voltar a 0.

Use `--play` para reproduzir a fila de eventos uma vez. Após o último evento o CLP continua em RUN. Encerre com Ctrl+C. Para executar as asserções e obter o relatório, use `run`.

### Endereços

A coluna de endereço usa o deslocamento de protocolo, com base zero. Se a IHM usa referências 40001, seu primeiro holding register corresponde ao deslocamento 0. Cada faixa tem 1.000 posições, limitada também pelo tamanho da área no perfil. `i` é o índice interno a partir de zero.

| Função de leitura | Endereço | Valor | Escrita com `--write` |
| --- | --- | --- | --- |
| 01 | i | Saída digital publicada | — |
| 01 | 1000 + i | Entrada digital | Comando ou entrada livre |
| 01 | 2000 + i | Marca BOOL | Sim |
| 02 | i | Entrada digital | — |
| 03 | i | INT | Sim |
| 03 | 1000 + 2i | DINT | Sim |
| 03 | 2000 + 2i | REAL | Sim |
| 03 | 3000 + 2i | Saída analógica REAL | — |
| 03 | 4000 + 2i | Entrada analógica REAL | Comando ou entrada livre |
| 03 | 5000 + 4i | TIME em ms | Sim |
| 04 | 2i | Entrada analógica REAL | — |
| 04 | 1000 + i | CV do contador | — |
| 04 | 2000 + 4i | ET do timer, em ms | — |

As funções de escrita são 05, 06, 15 (0x0F) e 16 (0x10); os códigos aparecem em decimal, com o hexadecimal entre parênteses. Use a 16 para escrever valores de várias palavras inteiros e alinhados. DINT e REAL ocupam duas palavras, TIME ocupa quatro. A palavra mais significativa vem primeiro. INT e DINT usam complemento de dois e REAL usa IEEE 754 de 32 bits. A leitura de entradas considera o forçamento. Sensores ligados à planta e saídas estão protegidos contra escrita direta.

O servidor verifica a requisição inteira antes de aplicar uma escrita múltipla. Rejeita quantidades inválidas, mudanças de faixa, NaN, infinito e escritas parciais. As leituras e escritas ocorrem entre scans. Os limites por requisição seguem a [especificação Modbus V1.1b3](https://www.modbus.org/docs/Modbus_Application_Protocol_V1_1b3.pdf). Um campo de dados inválido (valor de bobina diferente de `FF00`/`0000`, byte count que não bate com a quantidade) recebe a exceção 03 e a conexão continua aberta. Com o servidor somente leitura (o padrão, sem `--write`), qualquer função de escrita (05, 06, 15 e 16) recebe a exceção 01 (função ilegal), e o modo é verificado antes do campo de dados: uma bobina com valor inválido recebe 01 em somente leitura e 03 com `--write`.

## EtherNet/IP (CIP explícito)

O comando `clp-cli enip` inicia outra simulação independente e expõe as **tags simbólicas do projeto** por mensagens explícitas CIP, para uma IHM, SCADA ou outro CLP virtual. Ele escuta em TCP e UDP na porta `44818`, por padrão só em `127.0.0.1` e somente leitura; `--bind 0.0.0.0` (ou outro IPv4) e `--write` são opcionais e explícitos. Use `--play` para reproduzir a fila de eventos uma vez. Encerre com Ctrl+C.

```text
cargo run -p clp-cli -- enip examples/scenarios/motor.toml --write
```

Não há autenticação nem TLS, como no Modbus TCP; use uma rede de laboratório. O suporte é só a mensagens explícitas sobre TCP: **não** há I/O implícito (Classe 1/UDP 2222), conexões Classe 3 (`ForwardOpen`/`SendUnitData`), descoberta de tags (browse) nem outras redes industriais. Cada conexão TCP pode registrar uma sessão; ao cair a conexão, a sessão é liberada. `UnRegisterSession` não tem resposta e fecha a conexão.

### Descoberta e encapsulamento

- **UDP e TCP:** `ListIdentity` (`0x0063`) responde com um item de identidade CIP: versão de encapsulamento 1, endereço IPv4 local da escuta (com `--bind 0.0.0.0`, o IP da interface de saída escolhida para o cliente), vendor ID didático `0x1337` (não registrado na ODVA), tipo de dispositivo PLC `0x000E`, código de produto `0x0001`, revisão `1.0`, número de série `1`, nome `clpsim virtual PLC` e estado `3` (Operational). `ListServices` (`0x0004`) anuncia o serviço CIP (`0x0100`), nome `Communications`, versão 1 e capacidade `0x0020` (CIP sobre TCP). O endereço IPv4 no item de identidade vai em ordem de rede (big-endian), como pede o formato.
- **TCP:** `RegisterSession` (`0x0065`, versão de protocolo 1 e flags 0) devolve um identificador de sessão; `UnRegisterSession` (`0x0066`) encerra; `SendRRData` (`0x006F`) leva um item de endereço nulo e um item de dados não conectados (`0x00B2`) com a mensagem CIP; `NOP` (`0x0000`) não responde. `SendUnitData` (`0x0070`) com sessão válida e comandos desconhecidos respondem status de encapsulamento `0x0001`; sem sessão válida, `SendUnitData` responde `0x0064`.
- **Limites de proteção:** cada pacote de encapsulamento aceita até 1.024 bytes de dados (acima disso responde `0x0065` e fecha a conexão); até 32 sessões ativas; até 64 conexões TCP simultâneas (as excedentes são fechadas na aceitação); leitura parada por 30 s encerra a conexão. Há limite de 30 s para receber cada cabeçalho ou corpo e 5 s para escrever uma resposta. Cada conexão TCP aceita uma rajada de 128 requisições e repõe 128 por segundo; ao exceder, a conexão é fechada. A descoberta UDP aceita rajada de 32 datagramas por IP de origem e repõe 32 por segundo; excedentes são descartados e a tabela de clientes UDP é limitada a 128 endereços.

Status de encapsulamento: `0x0000` sucesso, `0x0001` comando inválido/não suportado, `0x0002` memória insuficiente (limite de sessões), `0x0003` dados malformados (inclusive CPF com itens errados ou versão/flags inválidas), `0x0064` sessão inválida ou de outra conexão, `0x0065` comprimento inválido (quadro acima do limite), `0x0069` versão de protocolo não suportada.

### Tags e tipos

A requisição CIP usa o segmento simbólico estendido ANSI (`0x91`) com o nome exato da tag em `Project.tags` (até 64 bytes UTF-8, comprimento ímpar completado com zero). O caminho tem um único segmento simbólico. São suportadas as tags escalares abaixo, sempre com **um elemento** por requisição (`Read Tag` `0x4C`, resposta `0xCC`; `Write Tag` `0x4D`, resposta `0xCD`):

| Tipo do clpsim | Tipo CIP | Bytes | Leitura / escrita |
| --- | --- | --- | --- |
| BOOL | `0x00C1` | 1 | Lê `0x00` (falso) ou `0xFF` (verdadeiro); escreve `0x00` como falso e qualquer outro byte como verdadeiro |
| INT | `0x00C3` | 2 | Inteiro com sinal, little-endian |
| DINT | `0x00C4` | 4 | Inteiro com sinal, little-endian |
| REAL | `0x00CA` | 4 | IEEE 754 de 32 bits, little-endian; escrita recusa NaN e infinito |
| TIME | `0x00DB` | 4 | Milissegundos com sinal, little-endian, de `0` a `2147483647`; valores negativos ou acima desse limite retornam erro de valor |

Cada escrita usa o mesmo cuidado do Modbus TCP: `--write` é obrigatório para qualquer `Write Tag`; saídas, entradas ligadas a sensores da planta que não sejam comandos e a planta desligada recusam escrita. Comandos e memória de usuário seguem graváveis com `--write`.

Erros CIP têm o formato `serviço|0x80`, byte reservado `0x00`, status geral e tamanho de status estendido `0x00` (sem dados):

| Status CIP | Significado |
| --- | --- |
| `0x03` | Valor/dados inválidos: quantidade de elementos diferente de 1, tipo ou tamanho não confere, valor malformado, NaN/infinito ou TIME fora da faixa |
| `0x04` | Erro de sintaxe do caminho: segmento diferente de `0x91`, caminho vazio ou com mais de 64 bytes, UTF-8 inválido, preenchimento não zero ou tamanho não bate |
| `0x05` | Tag desconhecida (ausente de `Project.tags`) |
| `0x08` | Serviço CIP não suportado (somente `Read Tag` e `Write Tag`) |
| `0x0F` | Permissão negada: servidor somente leitura, saída ou entrada de sensor protegida |
| `0x10` | Conflito de estado: planta desligada |

Testes em `crates/clp-cli/src/enip/tests.rs` cobrem layout dos quadros, descoberta UDP (inclusive identidade com bind wildcard), leitura/escrita de todos os tipos, erros CIP e de encapsulamento, somente leitura, limites de taxa, sessão, conexões e quadro, desconexão abrupta e o servidor Modbus via loopback (`modbus/tests.rs`).

## OPC UA

O comando `clp-cli opcua` inicia outra simulação independente e expõe as **tags escalares do projeto** por OPC UA binário sobre TCP, para uma IHM, SCADA ou cliente OPC UA genérico. Ele escuta em `127.0.0.1:4840` por padrão; `--bind`, `--port`, `--write` e `--play` são opcionais (`--play` reproduz a fila de eventos uma vez). Encerre com Ctrl+C. Sem `--write`, o servidor é somente leitura.

```text
cargo run -p clp-cli -- opcua examples/scenarios/motor.toml --write --play
```

Não há TLS, certificados nem usuários: o servidor aceita somente `SecurityPolicy#None` com identidade anônima, como os outros servidores didáticos. Use uma rede de laboratório.

### Serviços e sessão

- **Transporte UA-TCP:** `HEL`/`ACK`/`ERR`, `OPN`/`CLO` (canal seguro `None`, emissão e renovação), `MSG` e `CLO`. Cada mensagem deve caber em um único chunk final (`F`); chunks intermediários são recusados.
- **Serviços:** `OpenSecureChannel`, `CloseSecureChannel`, `GetEndpoints`, `CreateSession`, `ActivateSession` (token anônimo `anonymous`), `CloseSession`, `Browse`, `BrowseNext`, `Read`, `Write` e, para assinaturas, `CreateSubscription`, `ModifySubscription`, `DeleteSubscriptions`, `SetPublishingMode`, `CreateMonitoredItems`, `ModifyMonitoredItems`, `SetMonitoringMode`, `DeleteMonitoredItems`, `Publish` e `Republish`. O `Write` só existe com `--write`; sem ele, e para qualquer outro serviço não suportado, a resposta é `ServiceFault` com `BadServiceUnsupported`.
- **Sessão:** cada sessão pertence à conexão que a criou. Usar o token de sessão de outra conexão em `ActivateSession`, `Browse`, `BrowseNext`, `Read`, `Write`, assinaturas ou `CloseSession` devolve `BadSessionIdInvalid`; `CloseSession` libera o token, as assinaturas e os monitored items da sessão, e desconectar a conexão libera as sessões abertas por ela. `Browse`, `BrowseNext`, `Read`, `Write` e os serviços de assinatura exigem sessão ativada (`BadSessionNotActivated` antes de `ActivateSession` e `BadSessionIdInvalid` depois de `CloseSession`).

### Espaço de endereços e tipos

A hierarquia é fixa e determinística: `Objects` (`i=85`) → pasta `clpsim` (`ns=1;i=1`) → uma variável por tag escalar (`ns=1;s=<NomeDaTag>`). O namespace 1 usa `urn:clpsim:virtual-plc`; o namespace 0 é o padrão OPC UA. Tags de array e de UDT ficam de fora. `NodeId`s numéricos são normalizados para a forma canônica mais curta na leitura, então `Objects` e a pasta também são encontrados nas codificações `FourByte`/`Numeric` equivalentes (`ns=0;i=85`, `ns=1;i=1`).

| Tipo no clpsim | Tipo OPC UA | `DataType` | Codificação |
| --- | --- | --- | --- |
| `BOOL` | Boolean | `i=1` | 1 byte |
| `INT` | Int16 | `i=4` | inteiro de 16 bits com sinal |
| `DINT` | Int32 | `i=6` | inteiro de 32 bits com sinal |
| `REAL` | Float | `i=10` | IEEE 754 de 32 bits |
| `TIME` | Int32 | `i=6` | milissegundos (limitado a `i32::MAX` na leitura) |

Sem `--write`, todas as variáveis têm `AccessLevel` e `UserAccessLevel` = 1 (`CurrentRead`). Com `--write`, as tags de memória do usuário e de comandos da planta que aceitam escrita passam a 3 (`CurrentRead` | `CurrentWrite`); saídas e entradas ligadas a sensores da planta continuam com 1, como no Modbus TCP e no EtherNet/IP. Planta desligada não altera o `AccessLevel`, mas o `Write` é recusado. Todas as variáveis são escalares (`ValueRank = -1`). `Read` aceita os atributos `NodeId`, `NodeClass`, `BrowseName`, `DisplayName`, `Description`, `WriteMask`, `UserWriteMask`, `EventNotifier` (objetos), `Value`, `DataType`, `ValueRank`, `ArrayDimensions`, `AccessLevel`, `UserAccessLevel`, `MinimumSamplingInterval` e `Historizing`. Cada item retorna seu próprio `DataValue`: nó desconhecido (`BadNodeIdUnknown`), atributo inválido (`BadAttributeIdInvalid`), faixa de índice em escalar (`BadIndexRangeInvalid`) e codificação de dados (`BadDataEncodingUnsupported`) não derrubam os demais itens. `TimestampsToReturn` aceita `Source`, `Server`, `Both` e `Neither`; os carimbos usam o relógio virtual da simulação (determinísticos para a mesma seed e tempo virtual). Também é possível ler diretamente as variáveis padrão `ServerArray` (`i=2254`), `NamespaceArray` (`i=2255`), `StartTime` (`i=2257`), `CurrentTime` (`i=2258`) e `ServerStatus.State` (`i=2259`, valor 0 = Running), além dos nós de tipo `FolderType` (`i=61`) e `BaseDataVariableType` (`i=63`) referenciados por `HasTypeDefinition`.

### Write

`Write` grava o atributo `Value` (`13`) das tags escalares com o mesmo recorte de tipos da leitura: Boolean em BOOL, Int16 em INT, Int32 em DINT, Float finito em REAL e Int32 não negativo em milissegundos para TIME. Não há conversão implícita: outro tipo, array (inclusive codificado com o bit de dimensões), variante nula ou valor ausente devolve `BadTypeMismatch`; NaN/infinito em REAL e milissegundos negativos em TIME devolvem `BadOutOfRange`. `Status`, timestamps e picoseconds do `DataValue` são validados e ignorados.

O `WriteRequest` é processado por item, na ordem recebida, com a simulação travada durante a requisição inteira; a escrita acontece entre scans, no mesmo `Device` e com a mesma trava dos outros servidores. Cada `WriteValue` tem seu próprio status na resposta: um item recusado não desfaz os válidos. Se o corpo estiver truncado ou malformado, o serviço inteiro falha com `BadDecodingError` antes de aplicar qualquer escrita.

- Nó desconhecido: `BadNodeIdUnknown`. Atributo inexistente no nó: `BadAttributeIdInvalid`. Atributo existente que não seja `Value` (ou `Value` em nó somente leitura, como as variáveis padrão e os nós de tipo): `BadNotWritable`.
- `IndexRange` não vazio em escalar: `BadIndexRangeInvalid`.
- Sem `--write`: `BadServiceUnsupported` no serviço. Com `--write`, tag de saída, entrada ligada a sensor da planta ou qualquer tag não gravável: `BadNotWritable`.
- Planta desligada: `BadInvalidState` para qualquer escrita no `Value` de uma tag, inclusive saídas e sensores (a energia é conferida antes de a tag ser gravável); nós que não são tag ou outros atributos continuam `BadNotWritable`/`BadAttributeIdInvalid`. Requisição com zero itens devolve `BadNothingToDo`; acima de 1.024 itens, `BadTooManyOperations`.

### Assinaturas e monitored items

O servidor aceita até 4 assinaturas por sessão (`CreateSubscription`; a quinta devolve `ServiceFault`/`BadTooManySubscriptions`) e até 256 monitored items por sessão, somando todas as assinaturas (`CreateMonitoredItems` devolve `BadTooManyMonitoredItems` por item acima disso e os itens válidos do lote continuam sendo criados). `DeleteSubscriptions` remove as assinaturas e seus monitored items por id (`BadSubscriptionIdInvalid` por id ausente); `DeleteMonitoredItems` remove itens por id (`BadMonitoredItemIdInvalid` por id ausente). Listas vazias devolvem `BadNothingToDo` e listas acima de 1.024 itens, `BadTooManyOperations`.

- **Intervalos e revisão:** `publishingInterval` é revisado para 50 ms a 60 s (valores não finitos ou menores que 50 ms viram 50 ms; acima de 60 s viram 60.000 ms). `samplingInterval` também fica entre 50 ms e 60 s; `-1` usa o intervalo de publicação da assinatura. `maxKeepAliveCount` é revisado para 1 a 100 e `lifetimeCount` para pelo menos `3 * maxKeepAliveCount` (até 10.000); o `lifetimeCount` revisado é devolvido, mas a assinatura não expira sozinha: ela vive até `DeleteSubscriptions` ou o fim da sessão. `ModifySubscription` revisa os mesmos intervalos/limites e `maxNotificationsPerPublish` de uma assinatura existente (`BadSubscriptionIdInvalid` se o id não existe), reinicia o próximo ciclo de publicação a partir do instante atual e zera o contador de keep-alive. `SetPublishingMode` liga/desliga a publicação das assinaturas indicadas (resultado por id): desligada, a assinatura não gera novas notificações nem entrega mensagens já enfileiradas; mensagens preparadas e ainda não enviadas são descartadas sem consumir `sequenceNumber`, as mudanças pendentes são limpas, o keep-alive zera e os monitored items são reamostrados, então ao religar o valor mais recente é publicado no próximo ciclo com a próxima sequência não usada.
- **Monitored items:** só o atributo `Value` (`13`) de tag escalar legível do namespace `clpsim` pode ser monitorado, o mesmo espaço do `Read`. Nó desconhecido devolve `BadNodeIdUnknown`; pasta, variáveis padrão, tipos ou atributo diferente de `Value` devolvem `BadAttributeIdInvalid`; `indexRange` não vazio, `BadIndexRangeInvalid`; `dataEncoding` não vazia, `BadDataEncodingUnsupported`; modo fora de `Disabled`/`Sampling`/`Reporting`, `BadMonitoringModeInvalid`. `queueSize` é revisado para 1 e `discardOldest` é aceito (com fila 1 não há o que descartar). O filtro nulo usa o trigger `StatusValue`; o `DataChangeFilter` binário (`i=724`) é aceito com `deadbandType = None` e trigger `Status` (`0`), `StatusValue` (`1`) ou `StatusValueTimestamp` (`2`) — `deadbandType` diferente de zero devolve `BadDeadbandFilterInvalid`, filtro malformado/trigger inválido, `BadMonitoredItemFilterInvalid`, e outro filtro, `BadMonitoredItemFilterUnsupported`. `Sampling` coleta e atualiza a última amostra sem notificar; `Disabled` não amostra; `Reporting` gera `DataChange` quando o trigger muda (a primeira amostra sempre gera um `DataChange` em `Reporting`). O carimbo de origem é o tempo virtual da amostra; ao pedir `TimestampsToReturn`, o `DataValue` segue a mesma regra do `Read`. `ModifyMonitoredItems` atualiza por item `clientHandle`, `samplingInterval`, filtro/trigger, `queueSize` (revisado para 1) e `timestampsToReturn`; `BadMonitoredItemIdInvalid` para id ausente e os mesmos erros de filtro por item, e a mudança descarta a notificação ainda não enviada daquele item e o reamostra. `SetMonitoringMode` muda o modo dos itens indicados (`BadMonitoredItemIdInvalid` por id ausente; modo fora de 0..2 devolve `ServiceFault`/`BadMonitoringModeInvalid`): ao mudar o modo, a amostra e as notificações ainda não enviadas do item são descartadas e o item é reamostrado. `DeleteMonitoredItems` remove itens e também retira suas mudanças das mensagens ainda não enviadas; mensagens já enviadas na fila de retransmissão seguem até serem reconhecidas ou saírem da fila.
- **Publish e keep-alive:** o cliente mantém pedidos `Publish` pendentes; cada um é atendido com um `NotificationMessage` (até `maxNotificationsPerPublish` itens; 0 = sem limite explícito, limitado pelos 256 itens da sessão; excedentes ficam para o próximo ciclo, com `moreNotifications` indicando isso) ou com um keep-alive depois de `maxKeepAliveCount` ciclos de publicação sem notificações (sem `notificationData`, sem `results` e com o próximo `sequenceNumber`). As notificações usam `DataChangeNotification` (`i=811`) em `notificationData`, `publishTime` no relógio virtual e `sequenceNumber` crescente começando em 1 por assinatura, atribuído só quando a mensagem é efetivamente enviada. Mudanças de tag entre scans são amostradas quando o item vence; com fila 1, apenas o valor mais recente de cada item é mantido. Cada sessão aceita até 8 pedidos `Publish` pendentes (o nono devolve `ServiceFault`/`BadTooManyPublishRequests`); cada assinatura guarda até 16 mensagens de notificação pendentes (descarta a mais antiga acima disso) e até 16 mensagens enviadas na fila de retransmissão (descarta a mais antiga ao exceder). `availableSequenceNumbers` no `PublishResponse` lista as sequências enviadas ainda não reconhecidas; cada `PublishRequest` traz `subscriptionAcknowledgements` que removem da fila de retransmissão a sequência indicada (assinatura ou sequência desconhecida é ignorada), e `Republish(subscriptionId, sequenceNumber)` devolve a `NotificationMessage` guardada com a mesma sequência ou `ServiceFault`/`BadMessageNotAvailable` (assinatura inválida, `BadSubscriptionIdInvalid`). `Publish` sem assinatura devolve `ServiceFault`/`BadNoSubscription`; se todas as assinaturas forem apagadas com pedidos pendentes, eles recebem `BadNoSubscription`.
- **Sem bloquear o scan:** um `Publish` pendente fica guardado na sessão e não segura o mutex da simulação nem o loop de scan; a conexão continua lendo e respondendo outros pedidos (inclusive `Read`/`Write` na mesma conexão) e verifica o relógio virtual em intervalos curtos de 5 ms enquanto há `Publish` pendente. Fechar a sessão ou desconectar descarta assinaturas e pedidos pendentes. Fora do escopo: eventos/alarmes, histórico, métodos, arrays/UDTs, `ServerStatus`, `TransferSubscriptions`, `SetTriggering` e deadband.

### Browse e limites

`Browse` filtra por direção (`Forward`, `Inverse`, `Both`), tipo de referência com subtipos (`Organizes` `i=35` sob `HierarchicalReferences` `i=33` sob `References` `i=31`; `HasTypeDefinition` `i=40` sob `NonHierarchicalReferences` `i=32` sob `References` `i=31`), máscara de classe (`Object`, `Variable`) e máscara de resultado. Quando há mais referências do que `RequestedMaxReferencesPerNode` (ou do que o teto interno de 64 por resposta), o servidor devolve um `ContinuationPoint`; `BrowseNext` continua a lista ou libera o ponto com `releaseContinuationPoints = true`. Cada sessão guarda no máximo 16 pontos pendentes: pedir um novo acima disso devolve `ServiceFault`/`BadNoContinuationPoints` sem invalidar os existentes, e `BrowseNext`/`releaseContinuationPoints` liberam espaço. Em `BrowseNext`, os pontos só são consumidos, substituídos ou liberados depois de a resposta caber no limite de mensagem; uma resposta grande demais devolve `BadResponseTooLarge` e pode ser repetida com os mesmos pontos, enquanto chave repetida na mesma requisição ou ponto inexistente/item sem ponto seguem `BadContinuationPointInvalid`.

Limites padrão: mensagem de até 64 KiB, 64 conexões TCP simultâneas, 32 sessões, 16 pontos de continuação pendentes por sessão, 4 assinaturas e 256 monitored items por sessão, 8 `Publish` pendentes por sessão, 16 mensagens de notificação pendentes e 16 de retransmissão por assinatura, 1.024 operações por `Browse`/`BrowseNext`/`Read`/`Write`/listas de assinatura, rajada de 128 mensagens por conexão com reposição de 128 por segundo, 30 s para ler cada cabeçalho ou corpo e 5 s para escrever a resposta. Resposta codificada acima do limite de mensagem (por exemplo, um `Browse` com muitas operações) devolve `ServiceFault`/`BadResponseTooLarge` e mantém a conexão aberta; exceder o tamanho na entrada devolve `ERR` `BadTcpMessageTooLarge` e fecha a conexão. Exceder a taxa devolve `ERR` `BadTcpNotEnoughResources` e fecha a conexão; exceder conexões fecha o cliente extra na aceitação. O limite de mensagens, sessões, conexões e taxa pode ser reduzido nos testes; o recorte é o mesmo para todos os clientes. Alterar o loop de varredura ou a configuração do servidor não muda `clp-cli serve` (Modbus TCP) nem `clp-cli enip` (EtherNet/IP), que têm testes de regressão próprios.

## PLCopen XML

Use **Arquivo → Exportar → PLCopen XML** ou, em PowerShell e bash, `cargo run -p clp-cli -- export examples/scenarios/star_delta.toml -o partida.xml`. Para um programa avulso, use `export examples/programs/seal_mitsubishi.ld --profile mitsubishi`.

O arquivo contém uma POU `Main` em LD com barramentos, posições, referências entre elementos, ramos, comentários e variáveis. As E/S digitais recebem endereços IEC. As demais variáveis são locais e incluem o endereço de origem na documentação. Revise o mapeamento e os blocos disponíveis no ambiente de destino.

O cabeçalho usa uma data fixa (`1970-01-01T00:00:00Z`) em `creationDateTime`, sem ler o relógio do sistema: o mesmo projeto gera sempre o mesmo XML byte a byte.

- Suporta NO, NC, P, N, COIL, NOT_COIL, SET, RESET, TON, TOF, TP sem reset adicional, CTU, CTD, comparações, MOVE, ADD, SUB, MUL, DIV, MOD, NEG e ABS.
- `$ON` e `$OFF` viram constantes. Recursos específicos como PID, escala, data/hora (`RTC` e `SET_RTC`), `$FIRST`, blocos de usuário, saltos ou timers retentivos interrompem a exportação com diagnóstico. O projeto RON mantém a lógica inteira, as configurações e os cenários.
- Os XML de motor, diagnostic, star_delta, conveyor, traffic, tank, pneumatic e mixer foram validados com `xmllint` e o [XSD TC6 2.01](https://github.com/beremiz/beremiz/blob/master/plcopen/tc6_xml_v201.xsd), versão listada em [PLCopen Downloads](https://www.plcopen.org/downloads/). A validação verifica a estrutura do arquivo. A importação por ferramentas comerciais permanece sem teste.
