# Referência de programação

## Redes e operandos

Use uma rede por linha. Cada elemento tem nome, parênteses e argumentos separados por vírgulas. A continuidade elétrica passa da esquerda para a direita. Delimite caminhos paralelos com chaves e separe-os por `|`. Uma linha que começa por `//` é uma rede de comentário. A serialização padroniza espaços, mnemônicos e quebras de linha, preservando estrutura, ordem, operandos e comentários.

```text
{ NO(I0.0) | { NO(M0.0) | NO(Q0.0) } NC(I0.2) } NC(I0.1) COIL(Q0.0) // Selo
NO(Q0.0) TON(T0, T#2s)
NO(T0.Q) COIL(Q0.1)
```

O exemplo usa Siemens. As tags são identificadores que diferenciam maiúsculas de minúsculas. Cadastre-as no painel **Tags** ou na tabela `[tags]` do cenário. Endereços e mnemônicos ignoram caixa. A seção de [perfis](../DECISIONS.md) mostra os equivalentes em cada sintaxe.

Renomear uma tag pelo motor (`clp_ladder::rename_tag`) troca o nome no mapa de tags e atualiza referências em operandos, campos de UDT, índices de array e argumentos de `USE`, sem mexer em comentários, literais, endereços do perfil nem em nomes que apenas contêm o antigo. O nome novo precisa ser um identificador válido, livre, diferente de literal/endereço do perfil e de pinos de `FB`; em caso de erro, diagrama e tags ficam inalterados.

| Tipo | Literais | Exemplo de memória |
| --- | --- | --- |
| BOOL | `TRUE`, `FALSE` | `I0.0`, `M0.0`, `Q0.0` |
| INT | `42`, `INT#-2` | `MW0` |
| DINT | `DINT#70000` | `MD0` |
| REAL | `25.5`, `REAL#2` | `MR0`, `AI0`, `AQ0` |
| TIME | `T#250ms`, `T#3s`, `TIME#1m` | `MT0` |

Os tipos devem coincidir. `MOVE(1, MR0)` falha porque 1 é INT. Escreva `MOVE(1.0, MR0)`. O ponto é o separador decimal no programa e no CSV. Os colchetes nas assinaturas seguintes indicam argumentos opcionais.

## Instruções

| Operação | Operandos e efeito |
| --- | --- |
| `NO(x)`, `NC(x)` | Contato NA ou NF. `NA` e `NF` também são aceitos no texto |
| `P(x)`, `N(x)` | Borda de subida ou descida da variável BOOL |
| `COIL(q)`, `NOT_COIL(q)` | Escreve continuidade ou seu inverso |
| `SET(q)`, `RESET(q)` | Com continuidade, memoriza 1 ou 0 |
| `SR(q, reset)`, `RS(q, reset)` | A rede fornece SET. SR prioriza SET, RS prioriza reset |
| `TON(T0, PT [, reset])` | Retarda a ativação enquanto IN permanece ligado |
| `TOF(T0, PT [, reset])` | Retarda a desativação após IN cair |
| `TP(T0, PT [, reset])` | Pulso na subida de IN, sem novo disparo durante o pulso; ao vencer PT, Q cai e ET fica em PT até IN cair |
| `RTO(T0, PT [, reset])`, `TONR` | Acumula intervalos ligados até reset |
| `CTU(C0, PV [, reset])` | Soma 1 por subida e ativa Q quando CV ≥ PV |
| `CTD(C0, PV [, load])` | Carga de PV e decremento por subida. Q indica CV ≤ 0 |
| `CTUD(C0, PV, down [, reset [, load]])` | Sobe pela rede e desce por `down`. QU e QD indicam os dois limites |
| `EQ(a,b)`, `NE`, `GT`, `GE`, `LT`, `LE` | Igual, diferente, maior, maior ou igual, menor, menor ou igual. BOOL aceita EQ e NE |
| `MOVE(x,d)` | Copia para destino do mesmo tipo |
| `ADD(a,b,d)`, `SUB`, `MUL`, `DIV`, `MOD` | Aritmética INT, DINT ou REAL. MOD exige inteiros |
| `NEG(x,d)`, `ABS(x,d)` | Inversão de sinal e módulo numérico |
| `AND(a,b,d)`, `OR`, `XOR`, `NOT(a,d)` | Operações bit a bit em INT ou DINT |
| `SHL(x,n,d)`, `SHR`, `ROL`, `ROR` | Deslocamento lógico ou rotação. `n` é INT |
| `NORM_X(min,x,max,d)` | Escreve a fração REAL `(x-min)/(max-min)` |
| `SCALE_X(min,f,max,d)` | Escreve `min+f*(max-min)` no tipo dos limites |
| `PID(sp,pv,kp,ki,kd,auto,manual,d [,min,max])` | `auto` é BOOL. Demais operandos são REAL. A saída padrão vai de 0 a 100 |
| `RTC(ano,mês,dia,hora,minuto,segundo,dia_semana [,timestamp])` | Lê o relógio de calendário em destinos INT ou DINT: ano (1970–9999), mês (1–12), dia, hora (0–23), minuto e segundo (0–59) e dia da semana (`0` domingo a `6` sábado). O destino TIME opcional recebe os milissegundos desde `1970-01-01 00:00:00 UTC` |
| `SET_RTC(ano,mês,dia,hora,minuto,segundo)` | Com continuidade, acerta o relógio de calendário para a data/hora UTC no instante do scan. Aceita operandos INT ou DINT, valida a data (inclusive ano bissexto) e falha com mensagem clara se for inválida |

Em `NORM_X` e `SCALE_X`, `min >= max` é faixa inválida: o destino recebe zero e o bloco devolve ENO falso; em `NORM_X` com `min = max`, `$DIV0` também é ligado.

A continuidade anterior alimenta IN dos timers e a entrada de contagem dos contadores. Os blocos devolvem Q. Leia `T0.IN`, `T0.PT`, `T0.Q`, `T0.ET`, `C0.Q`, `C0.QU`, `C0.QD` e `C0.CV`. Use só uma instrução de contagem ou temporização por instância. PT é TIME e PV é INT. Use `T0` ou `C0` para ler Q.

### Sintonia assistida de PID

O comando `clp-cli pid-tune <cenário> [--method degrau|rele] [--setpoint VALOR] [--output %] [--step %]` roda um experimento determinístico na planta do cenário (`oven` ou `tank`) e sugere ganhos para o bloco `PID`, sem alterar o programa, o projeto nem o comportamento do `PID`:

```text
cargo run -p clp-cli -- pid-tune examples/scenarios/oven.toml
Planta Forno (oven) · método degrau
Kp 1.802 · Ki 0.2172 · Kd 0.0000
Faixa de validade: PV 150.08 °C a 163.41 °C · saída 56.8 % a 62.8 %
Modelo FOPDT: ganho 2.220 por % de saída (PV em °C) · constante de tempo 8.30 s · atraso 0.00 s
```

Os ganhos sugeridos valem na **faixa de validade** de PV e de saída coberta pelo ensaio: a planta é identificada localmente ao ponto de operação. Fora dessa faixa, especialmente em plantas não lineares como o tanque, repita a sintonia em outro ponto com `--output` e `--step`.

- **Degrau (`--method degrau`, padrão):** mantém a saída em `--output` por 120 s para estabilizar, aplica `--step` por 120 s e identifica um modelo de primeira ordem com atraso (FOPDT) pelos cruzamentos de 28,3% e 63,2% da resposta. A regra IMC/SIMC usa `lambda = max(atraso, τ/4)`, `Kp = τ / (K * (lambda + atraso))`, `Ti = min(τ, 4 * (lambda + atraso))`, `Ki = Kp / Ti` e `Kd = 0` (o degrau sugere PI; a derivativa fica com o relé). No forno, o preset parte de 56,8% e aplica 6%; no tanque (válvula aberta e bomba desligada), parte de 45,6% e aplica 4%.
- **Relé (`--method rele`):** realimenta um relé com histerese em torno de `--setpoint`, mede pelo menos 3 ciclos estáveis após descartar o transitório e aplica Tyreus-Luyben (`Kp = Ku / 2.2`, `Ti = 2.2 * Pu`, `Td = Pu / 6.3`, `Ki = Kp / Ti`, `Kd = Kp * Td`). Exige um processo com atraso ou dinâmica de ordem superior para sustentar a oscilação; por isso as plantas `oven` e `tank`, ambas de primeira ordem, são recusadas com orientação para usar o degrau. O teste de relé é validado no núcleo em processo de terceira ordem.

Os experimentos usam a seed, o passo e a variação do cenário, portanto repetem o mesmo resultado. A CLI imprime também o modelo identificado (FOPDT no degrau; `Ku` e `Pu` no relé).

### Data/hora determinística

O relógio de calendário usa a época fixa `1970-01-01T00:00:00 UTC` e só avança com o relógio virtual da simulação (`Clock.now_ms`), em UTC, sem horário de verão, segundo intercalar nem leitura do relógio do sistema. A semana segue `0` = domingo … `6` = sábado. `clp_core::DateTime` expõe as conversões puras (`from_epoch_ms`, `from_fields`, `to_epoch_ms` e `weekday`) e o `Plc` oferece `rtc_ms`, `rtc_datetime`, `set_rtc_ms` e `set_rtc`.

- **`RTC`** copia os campos do relógio para sete destinos INT ou DINT; o oitavo argumento, opcional e do tipo TIME, recebe o carimbo em milissegundos desde a época. Sem continuidade, nada é escrito.
- **`SET_RTC`** acerta o relógio para a data/hora informada no instante do scan em que a rung conduz; o tempo decorrido para timers e histórico continua o mesmo. Datas inválidas (por exemplo `29/02` em ano não bissexto, ano antes de 1970, hora 24 ou minuto 60) param o CLP com falha `SET_RTC: ...` sem alterar o relógio. Um acerto anterior ao tempo virtual já decorrido não recua o relógio além disso: o valor é limitado (`clamp`) a `1970-01-01T00:00:00 UTC` mais o tempo virtual decorrido desde o início da simulação.
- O exemplo abaixo acerta o relógio no primeiro scan e compara o horário com o expediente das 8 às 18 h; `DINT#` mantém o tipo dos destinos DINT:

```text
NO($FIRST) SET_RTC(2026, 12, 20, 8, 0, 0)
NO($ON) RTC(MD0, MD1, MD2, MD3, MD4, MD5, MD6, MT0)
GE(MD3, DINT#8) LT(MD3, DINT#18) COIL(Q0.0)
```

Reiniciar o CLP (`Plc::restart`, frio ou a quente) zera o acerto e o relógio volta à época padrão até o programa chamar `SET_RTC` de novo. Partida a quente, hot-swap e snapshots preservam o relógio. O acerto vale só para a simulação em memória: não é gravado no projeto `.clpsim` nem em `.ron`; ao reabrir o projeto, o relógio começa em `1970-01-01 00:00:00 UTC` até o programa acertá-lo. Persistir o horário no arquivo do projeto fica para depois. `RTC` e `SET_RTC` estão nos cinco perfis, não têm tradução portátil no PLCopen XML (a exportação avisa) e continuam inteiros no projeto RON e no texto `.ld`.

### Fluxo de execução

```text
NO(I0.0) JMP(skip)
CALL(count)
LABEL(skip)
USE(left, edge, I0.1, Q0.0)
USE(right, edge, I0.2, Q0.1)
SUBROUTINE(count)
ADD(MW0, 1, MW0)
RET()
END()
FB(edge, input, output)
P(input) COIL(output)
END()
```

`JMP` usa um `LABEL` local. `CALL` executa uma sub-rotina até `RET()` ou `END()`. `USE` cria uma instância nomeada de um `FB` e associa os parâmetros por posição. Cada pino é substituído pelo argumento real também em campos de UDT e elementos de array (`Arr[0]`), inclusive quando o pino é usado como índice variável (`Arr[Idx]`). Cada instância tem sua própria memória de borda. Passe timers, contadores e registradores distintos se o bloco precisa deles. Os nomes dos pinos do `FB` não podem ser literais reservados (`TRUE`, `FALSE`); literais continuam válidos como argumentos reais do `USE`. Cada `FB` exige pelo menos um pino, e o corpo do bloco é validado mesmo sem nenhum `USE`, sem gerar redes extras; cada campo de UDT e cada elemento de array tem tipo próprio, e um índice variável precisa ser INT ou DINT. O compilador aceita `USE` no programa principal e em sub-rotinas. `RET` só é aceito dentro de `FB` ou `SUBROUTINE`; no programa principal é erro de compilação. `LABEL`, `SUBROUTINE`, `FB` e `END` ocupam uma rede isolada. `JMP`, `CALL`, `USE` e `RET` encerram a rede fora de ramos.

### Pilha de chamadas

O programa compilado guarda `Program.routines` (`Routine { entry, name, transparent }`): cada `SUBROUTINE`, instância de `FB`/`USE` e POU (`FC`/`FB`) tem entrada e nome estável; os invólucros internos que só copiam parâmetros de POU são marcados `transparent` e não aparecem como quadros próprios. `Plc::call_stack()` devolve `Vec<CallFrame>` (rotina, entrada, rede da chamada, rede de retorno e rede atual) somente quando o scan está pausado por breakpoint, por fases ou por um passo depurado; entre scans, a lista fica vazia e **nenhuma alocação é feita por scan**. O limite de 128 chamadas, o custo e o resultado do scan não mudam. A pilha é preservada em `Snapshot`/restauração e partida a quente e zerada em STOP (inclusive falhas durante o scan ou uma fase), `Plc::restart`, `warm_start`, hot-swap, fim de scan e troca de modo; a recursão acima do limite continua parando o CLP com `Pilha de chamadas excedida`. Quando a pausa cai dentro de um invólucro transparente de chamada de POU, o último quadro visível mostra a rede atual do invólucro em vez de ficar sem origem.

### Passo de depuração

`Plc::step_debug(StepKind::{Into, Over, Out}) -> Result<StepOutcome, Error>` executa um passo a partir de um scan pausado por breakpoint, fase ou passo anterior e devolve `StepOutcome::{Idle, Paused(source), Complete}`. **Into** executa uma rede e, quando ela é um `CALL` tomado, para antes da primeira rede da rotina chamada; **Over** executa a chamada inteira (incluindo aninhadas) e para na rede seguinte do chamador; **Out** executa até o `RET` da rotina atual e para na rede de retorno do chamador visível (na Main, conclui o scan). `CALL` não tomado, `RET`, última rede e fim de scan têm parada definida; o passo ignora breakpoints enquanto avança, não produz `Outcome::Breakpoint`, mantém `call_stack()` coerente e marca `Plc::step_paused()`. Invólucros transparentes de POU não são parada, e `Sair` atravessa o invólucro até o chamador visível. Fora de pausa, devolve `Idle`; `Plc::can_debug_step()` informa se os comandos estão disponíveis. O estado de pausa do passo entra em `Snapshot`/`restore` e é limpo em STOP/erro, `restart`, `warm_start`, hot-swap, fim de scan e troca de modo; `scan`, `step` e `step_phase` normais mantêm custo e resultado, e `step_phase()` depois de um passo parcial continua o mesmo scan na próxima rede. No `Simulation`, `step_debug` mantém planta, relógio e saídas físicas congelados enquanto o passo deixa o scan parcial; ao completar, publica saídas, avalia alarmes e avança `next_scan_ms` como no `WriteOutputs` das fases.

## Criar um cenário

Na bancada, abra o painel **Exercício** e a aba **Cenário** para montar o roteiro sem editar arquivos: ali você escolhe a duração, a seed, os eventos (`set`, `force`, `release`, `fault`, `clear`) e as verificações (`at`, `always`, `by`) do cenário ativo, com listas para ação, alvo, falha e valor conforme o tipo da porta. O conteúdo fica no projeto salvo em `.ron`, e os botões **Reproduzir cenário** e **Verificar** rodam o que está na tela.

Para criar um cenário em arquivo TOML, copie [motor.toml](../examples/scenarios/motor.toml) ao lado do original e mantenha o programa indicado ou crie outro arquivo `.ld`. Os caminhos do programa e de um perfil TOML personalizado são relativos à pasta do cenário. Para testar um programa com tags, rode `cargo run -p clp-cli -- run examples/scenarios/motor.toml --no-trace` com o nome da cópia.

| Campo | Uso |
| --- | --- |
| `name` e `description` | Título e enunciado da aula |
| `profile` | `iec`, `siemens`, `slc`, `mitsubishi`, `clic` ou caminho para perfil TOML |
| `plant`, `program` | Identificador de processo e caminho para o Ladder |
| `seed`, `duration_ms` | Semente inteira e duração virtual |
| `scan_ms`, `step_ms` | Períodos do CLP e da planta. Padrões de 10 e 5 ms |
| `retain` | Lista de endereços ou símbolos preservados em reinício a quente |
| `[variation]` | `spread` entre 0 e 0,9, `noise` para amplitude do ruído e `drift_per_s` para deriva por segundo |
| `[wiring]` | Uma ligação por porta. Comandos e sensores vão a entradas, atuadores a saídas. Cada sensor ou comando ocupa uma entrada exclusiva |
| `[tags]` | Nome e endereço no perfil selecionado |
| `[[alarms]]` | Lista opcional de alarmes do cenário: `name`/`nome`, `message`/`mensagem`, `priority`/`prioridade` e `tag` booleana |
| `[[events]]` | Evento em `at_ms`, com ação e alvo |
| `[[assertions]]` | Tipo de verificação, expressão, tempo quando aplicável e dica de correção |

Os roteiros da pasta [scenarios](../examples/scenarios/) mostram as portas de todos os modelos. A planta aceita passo de 1 a 1.000 ms. O cenário limita a duração a dez milhões de intervalos do menor período. Um trecho de roteiro para a partida direta pode conter os seguintes eventos e verificações.

```toml
[[events]]
at_ms = 100
action = "set"
target = "start"
value = true

[[events]]
at_ms = 200
action = "set"
target = "start"
value = false

[[assertions]]
kind = "at"
at_ms = 300
expr = "KM == true"
message = "Verifique o contato de selo."

[[assertions]]
kind = "always"
expr = "!(STOP && KM)"
message = "A parada deve prevalecer."

[[assertions]]
kind = "by"
at_ms = 1000
expr = "state.rpm > 500.0"
message = "Verifique o comando e o retorno do motor."
```

- `set` atribui `value` a um comando ou memória editável. `force` fixa uma E/S em `value` e `release` remove a força. O alvo pode ser uma porta, símbolo ou endereço. Em STOP, saídas não forçadas vão a 0 no campo e na planta; uma saída forçada continua com o valor forçado, e `release` em STOP leva a saída a 0.
- `fault` aplica `fault = "stuck_low"`, `"stuck_high"`, `"intermittent"`, `"broken_wire"`, `"unresponsive"`, `"overload"`, `"valve_stuck"` ou `"frozen"` à porta correspondente. Em portas digitais, `stuck_high` e `stuck_low` forçam 1 e 0; em portas analógicas levam a leitura ao máximo e ao mínimo da faixa da porta (tanque e misturador 0 a 100 %, forno 0 a 300 °C, câmara fria -20 a 40 °C, elevador 1 a 3). `frozen` mantém o valor que o sensor ou comando tinha no instante da falha, em portas digitais e analógicas. Para queda de energia use `target = "power"` com `fault = "power_loss"`. `clear` remove a falha do alvo. Consulte [diagnostic.toml](../examples/scenarios/diagnostic.toml).
- `ack` reconhece o alarme cujo nome está em `target` e `ack_all` reconhece todos os alarmes pendentes sem `target` (o TOML omite `target`/`value` no `ack_all`, e um `target` preenchido é recusado na validação). Como na bancada, reconhecer não apaga o alarme enquanto a condição existir e um nome de alarme inexistente é recusado. Declare os alarmes no próprio cenário com `[[alarms]]`; o formato aceita `name`/`nome`, `message`/`mensagem`, `priority`/`prioridade` (`low`, `medium`, `high`, `critical` ou `baixa`, `media`, `alta`, `critica`) e `tag` booleana. Veja [alarmes.toml](../examples/scenarios/alarmes.toml) e a aula `alarmes`.
- `at` verifica no instante definido, `always` exige a expressão em todos os instantes avaliados e `by` aceita o primeiro sucesso até o prazo inclusive. As expressões aceitam `!`, `&&`, `||`, parênteses, `==`, `!=`, `<`, `<=`, `>` e `>=`. Use `powered`, símbolos, endereços, `port.nome`, `state.nome` e os indicadores de alarme: `alarm["Nome"].active`, `.unacknowledged`, `.pending` e `.history` (esta última é a contagem de eventos do alarme no histórico); os totais do projeto ficam em `alarms.active`, `alarms.unacknowledged`, `alarms.pending` e `alarms.history`. Nomes com acentos ou espaços vão entre aspas duplas dentro da expressão (em TOML use string literal com aspas simples, `expr = 'alarm["Sobrecarga"].active'`).
- O programa vê a imagem de entrada capturada no último scan. `port.nome` permite verificar a leitura de campo entre scans. `state.nome` mostra a variável física independentemente de falhas no sensor.
- Para reproduzir uma aula em outra máquina use o arquivo RON salvo na GUI ou gerado por `convert`. Ele inclui os dados do perfil e o programa. Edite o campo `active` para selecionar outro cenário do vetor `scenarios` pelo índice de base zero.
