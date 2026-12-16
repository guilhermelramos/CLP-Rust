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

## PLCopen XML

Use **Arquivo → Exportar → PLCopen XML** ou, em PowerShell e bash, `cargo run -p clp-cli -- export examples/scenarios/star_delta.toml -o partida.xml`. Para um programa avulso, use `export examples/programs/seal_mitsubishi.ld --profile mitsubishi`.

O arquivo contém uma POU `Main` em LD com barramentos, posições, referências entre elementos, ramos, comentários e variáveis. As E/S digitais recebem endereços IEC. As demais variáveis são locais e incluem o endereço de origem na documentação. Revise o mapeamento e os blocos disponíveis no ambiente de destino.

O cabeçalho usa uma data fixa (`1970-01-01T00:00:00Z`) em `creationDateTime`, sem ler o relógio do sistema: o mesmo projeto gera sempre o mesmo XML byte a byte.

- Suporta NO, NC, P, N, COIL, NOT_COIL, SET, RESET, TON, TOF, TP sem reset adicional, CTU, CTD, comparações, MOVE, ADD, SUB, MUL, DIV, MOD, NEG e ABS.
- `$ON` e `$OFF` viram constantes. Recursos específicos como PID, escala, `$FIRST`, blocos de usuário, saltos ou timers retentivos interrompem a exportação com diagnóstico. O projeto RON mantém a lógica inteira, as configurações e os cenários.
- Os XML de motor, diagnostic, star_delta, conveyor, traffic, tank, pneumatic e mixer foram validados com `xmllint` e o [XSD TC6 2.01](https://github.com/beremiz/beremiz/blob/master/plcopen/tc6_xml_v201.xsd), versão listada em [PLCopen Downloads](https://www.plcopen.org/downloads/). A validação verifica a estrutura do arquivo. A importação por ferramentas comerciais permanece sem teste.
