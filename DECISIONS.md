# Decisões técnicas do clpsim

## Telemetria MQTT

O comando `clp-cli telemetry` publica o estado da planta e os sinais ligados em JSON, mas só existe com `--features mqtt`, que fica desligado por padrão: a compilação normal não abre nenhuma conexão de saída. O conteúdo vem apenas da simulação (tempo virtual `t_ms`, estado e sinais em ordem fixa de chaves), então a mesma seed publica as mesmas mensagens; o relógio de parede só dita o ritmo. A publicação usa QoS 0 e descarta a amostra se a fila encher, para um broker lento nunca atrasar o scan. O tópico é `<prefixo>/<planta>/telemetry`. Usuário e senha vêm só das variáveis `CLPSIM_MQTT_USER` e `CLPSIM_MQTT_PASSWORD`, nunca de argumento (que apareceria na lista de processos) nem de arquivo do projeto. Como esta versão não inclui TLS, a senha só é aceita com broker em `localhost` ou em endereço de loopback; um broker remoto fica para quando houver uma decisão sobre TLS e certificados.

## Objetivo e perfis

O simulador usa um modelo didático comum inspirado na IEC 61131-3. As diferenças entre perfis se concentram em sintaxe, recursos, limites e resolução. Os arquivos TOML fornecem os parâmetros completos. Não há emulação de firmware, barramento, rack, remanência de fabricante, protocolos proprietários ou formato de projeto comercial.

| Área | [IEC](profiles/iec.toml) | [S7](profiles/siemens.toml) | [SLC](profiles/slc.toml) | [FX](profiles/mitsubishi.toml) | [Clic](profiles/clic.toml) |
| --- | --- | --- | --- | --- | --- |
| Primeira entrada | %IX0.0 | I0.0 | I:0/0 | X0 | I1 |
| Primeira saída | %QX0.0 | Q0.0 | O:0/0 | Y0 | Q1 |
| Primeira marca | %MX0.0 | M0.0 | B3:0/0 | M0 | M1 |
| INT | %MW0 | MW0 | N7:0 | D0 | W1 |
| DINT | %MD0 | MD0 | L9:0 | DD0 | indisponível |
| REAL | %MR0 | MR0 | F8:0 | R0 | indisponível |
| TIME | %MT0 | MT0 | ST10:0 | TM0 | TM1 |
| Entrada analógica | %IW0 | AI0 | I:1.0 | AI0 | AI1 |
| Saída analógica | %QW0 | AQ0 | O:1.0 | AO0 | indisponível |
| Timer e contador | T0 e C0 | T0 e C0 | T4:0 e C5:0 | T0 e C0 | T1 e C1 |
| Resolução | 1 ms | 1 ms | 10 ms | 10 ms | 100 ms |
| Watchdog | 50 ms | 50 ms | 50 ms | 50 ms | 5 ms |

- **IEC genérico** usa bits por byte e extensões `%MR` e `%MT`. O analógico usa REAL mesmo com a grafia `%IW` e `%QW`.
- **Siemens** usa I, Q e M por byte. As áreas MW, MD, MR e MT são vetores tipados independentes. O número seleciona o elemento, sem sobreposição entre bytes, words e dwords. Não há DB ou OB.
- **SLC 500** usa grupos de 16 bits. Os arquivos numéricos e os nomes de analógicos foram simplificados. ST10 representa tempo em ms. T4 e C5 adotam campos comuns ao simulador, em vez de uma estrutura binária de arquivo SLC.
- **Mitsubishi FX** numera X e Y em octal, de modo que X10 é a nona entrada. As demais áreas usam decimal. DD, R, TM, AI e AO são bancos separados. Os timers seguem uma única resolução.
- **WEG Clic02** começa em 1, com 8 entradas e 4 saídas digitais, 2 entradas analógicas, 32 marcas e um subconjunto de instruções. As faixas e os nomes foram escolhidos para exercícios de pequeno porte.
- A conversão mantém área e índice. Ela reescreve endereços do diagrama, símbolos, fiação, retenção, eventos e asserções. Um limite incompatível ou instrução ausente impede a troca. A resolução do destino pode afetar tempos. Rode as asserções após converter.

Para criar um perfil com sintaxe existente, copie um TOML, altere os limites e a lista de instruções e carregue-o pela GUI ou pelo caminho no cenário. Uma sintaxe nova requer um mapeamento em `clp-profiles`. O núcleo permanece independente das grafias.

## Portão automático

A planta `gate` simula um portão de correr: folha em trilho, fins de curso `closed` e `opened`, motores `opening` e `closing`, sinaleira `lamp` e dois comandos, `remote` (pulso) e `car` (o carro que corta o feixe da fotocélula enquanto o valor estiver mantido). Como o modelo só enxerga os atuadores, o programa lê o carro direto como entrada `CAR`, no mesmo desenho das chamadas do elevador. A folha leva 6 s para percorrer o trilho na velocidade nominal. A grandeza `state.strain` soma os segundos em que um motor empurrou a folha já parada no fim do trilho, o que acontece quando o fim de curso falha; `state.conflict` indica os dois motores ligados. A sinaleira do desenho pisca a 2 Hz pelo tempo virtual; o sinal `lamp` do CLP é contínuo. O exemplo reverte a abertura quando o carro corta o feixe durante o fechamento e fecha sozinho depois de 3 s aberto.

## Modelo de execução

1. Em RUN, o CLP captura as entradas e atualiza os bits de sistema. As redes seguem a ordem do programa. Cada ramo recebe a continuidade da junção anterior. Todos são avaliados para atualizar estados de borda e tempo, e a saída da junção é o OU dos resultados.
2. Escritas ficam visíveis na imagem às instruções seguintes. A última bobina normal ou negada vence e uma duplicata gera aviso. Bobinas SET e RESET só escrevem quando energizadas. O forçamento de E/S prevalece na leitura e na publicação.
3. A publicação das saídas e o avanço do relógio ocorrem ao final do scan. STOP e PROGRAM desenergizam as saídas de campo. A pausa mantém o estado. Um ponto de parada suspende a execução antes da rede, preservando a captura e a pilha. Um passo completa o scan mesmo se houver outros pontos de parada.
4. O relógio do CLP soma `period_ms` por scan concluído. A velocidade afeta apenas quantos scans são solicitados por quadro. O watchdog cobra 1 µs por cabeçalho de rede e por elemento despachado, inclusive junção. Ao fim da rede, ultrapassar o limite trava STOP até um reinício. A pilha de chamadas admite 128 níveis.
5. `$FIRST` vale no primeiro scan após a entrada em RUN. `$ON` e `$OFF` são constantes. `$CLK10`, `$CLK2` e `$CLK1` são ondas quadradas inicialmente altas de 10, 2 e 1 Hz. A imagem amostra o clock virtual na abertura do scan. `$OVERFLOW` e `$DIV0` são limpos na abertura e acumulam ocorrências até o fim do scan.
   `Plc::step_phase` avança o scan em fases observáveis: ler entradas, executar cada rede e escrever saídas. O relógio e os carimbos de mudança só avançam na última fase; entre fases o CLP fica pausado e um `scan`, `step` ou `set_mode(Run)` retoma a mesma execução sem reler entradas.
6. STOP → RUN mantém as forças. Uma partida a quente zera o relógio, a pilha e os estados transitórios, preserva as forças e a memória indicada em `retain`. A partida a frio também limpa valores retentivos e forças. E/S e bits de sistema não aceitam retenção. Na queda de energia, o processo físico continua, o CLP reinicia a quente e retoma o modo anterior quando a alimentação volta.
7. Cada endereço guarda o instante virtual (scans e ms) da última troca do seu valor efetivo, forçamento incluído (`Memory::last_change` e `Memory::changes_since`). A comparação ocorre ao final de cada scan concluído, com o relógio já avançado, então um valor que troca e volta dentro do mesmo scan não é registrado. O forçamento é registrado na hora, com o instante do último scan. Os reinícios apagam esse histórico.

## Notas da turma

`clp-cli grade pasta --scenario motor` verifica todo arquivo `.ld` direto na pasta (sem descer em subpastas, extensão sem distinguir maiúsculas) contra o mesmo cenário e escreve um CSV `arquivo,aprovadas,total,nota,erro`. O cenário é um arquivo ou o id de uma aula embutida. A nota é a porcentagem de asserções aprovadas, arredondada para cima na metade. Um arquivo que não lê, não compila ou não liga as portas recebe nota 0 com a mensagem na coluna `erro`, e a correção continua nos demais. As linhas seguem a ordem alfabética do nome do arquivo, com LF e campos entre aspas quando têm vírgula, aspas ou quebra de linha, então a mesma turma gera sempre o mesmo CSV. O programa do aluno substitui o do cenário e todo o resto (planta, seed, ligações, eventos) fica igual; a nota não depende do relógio nem de números aleatórios.

## Instruções

- P e N memorizam o valor do operando mesmo sem continuidade à esquerda. O valor anterior inicial é falso. O estado pertence à ocorrência da instrução. SR é dominante em SET e RS em reset.
- Os timers medem tempo virtual inteiro, truncado à resolução do perfil. A primeira amostra ativa parte de ET zero. O reset opcional tem prioridade e PT é relido a cada chamada. TON volta a zero com IN falso. TOF inicia na queda, cancela com nova subida e permanece vencido até outro ciclo. TP ignora novas subidas enquanto o pulso está ativo.
- RTO e TONR são sinônimos. Somam os intervalos habilitados e preservam ET durante pausas de IN. ET exibido é limitado a PT. Marcar um campo de timer ou contador como retentivo abrange a instância inteira. RTO recupera ET retido na partida a quente. Os temporizadores comuns reiniciam a contagem ao serem chamados.
- A contagem é por borda de subida com CV de 16 bits. Reset precede carga. Subida e descida simultâneas de CTUD se anulam. CTD carrega PV por `load`. A contagem continua além de PV até saturar nos limites de INT.
- INT e DINT têm sinal e saturam em excesso de faixa. REAL usa `f32` finito. Overflow aritmético acende `$OVERFLOW`. DIV e MOD por zero gravam zero e ativam `$DIV0`. DIV inteira trunca para zero. Deslocamentos são lógicos e zeram a partir da largura da palavra. Rotações usam o resto pela largura. Um deslocamento negativo literal é inválido e um valor negativo em execução gera zero e overflow.
- NORM_X e SCALE_X permitem extrapolar a faixa. Limites iguais na normalização produzem zero e `$DIV0`. Destinos inteiros arredondam ao mais próximo, com empates para longe de zero.
- PID usa ganhos paralelos, tempo em segundos e derivada sobre a variável medida. A integral avança até o limite, interrompe o acúmulo que aprofundaria a saturação e aceita a correção no sentido oposto. O modo manual limita a saída e rastreia a integral para a volta ao automático. Sem continuidade o bloco grava zero e descarta a amostra anterior.
- Conversões (fase 2): `CONV(valor, destino)` converte entre INT, DINT, REAL e TIME (ms) pelo tipo do destino. REAL para inteiro arredonda ao par mais próximo (IEC 60559, como `ROUND` do S7-1200); `ROUND` e `TRUNC` exigem REAL e gravam INT, DINT ou REAL (só a parte inteira). Fora da faixa satura e acende `$OVERFLOW`. `LIMIT(MN, IN, MX, destino)` e `SEL(G, IN0, IN1, destino)` seguem a ordem IEC; com MN > MX o valor passa sem limite e a continuidade após o bloco cai (ENO falso, como no S7-1200). `MIN` e `MAX` aceitam de 2 a 8 valores do mesmo tipo. `SQRT` e `EXPT` gravam REAL; raiz de negativo ou potência sem resultado real grava 0,0 e acende `$OVERFLOW`, resultado infinito satura em ±`f32::MAX`. `EXPT` usa `libm::pow` para dar o mesmo bit no Windows e no Linux. `TEST_BIT(palavra, n)` é um contato; `SET_BIT` e `RESET_BIT` escrevem só energizados e `OUT_BIT` copia a continuidade para o bit, como uma bobina. Valem em INT (bits 0 a 15) e DINT (0 a 31); índice literal fora da faixa é erro de compilação e índice variável fora da faixa é falha do CLP. O Clic não tem essas instruções.
- O programa principal salta as declarações. A implementação associa parâmetros de FB por posição e compila uma cópia por instância, com estado próprio. As referências explícitas à memória são compartilhadas. O validador limita a profundidade de ramos a 32 níveis.

## Câmara fria

A planta `coldroom` é nova porque nenhuma outra tem uma grandeza que só piora quando o aluno esquece uma proteção: a serpentina forma gelo enquanto o compressor roda e perde rendimento. O modelo lê apenas `compressor`, `heater` e `warning`. A porta abre sozinha por um calendário em tempo virtual (8 s a cada 80 s), porque os modelos não veem os controles; o aluno só a vê pelo sensor `door`. O sensor `ice` liga com 50 % de gelo e desliga com 3 %, como um pressostato com histerese. A resistência de degelo derrete o gelo e aquece a câmara, então ligar compressor e resistência juntos desperdiça energia e a asserção `always` do cenário pega isso. O estado `peak` guarda a maior temperatura depois da primeira descida até 6 °C, para o cenário medir o desvio sem aritmética na expressão. Uma variação de 3 % (`spread`) vem da semente.

## Dicas em níveis

Cada asserção pode trazer `hints`, uma lista da dica mais vaga à mais próxima da solução. `Assertion::hint(nível)` começa em 0 e repete a última dica além do fim da lista. Sem `hints`, a `message` serve como dica única. Quem escolhe o nível é a interface, por exemplo subindo um nível a cada Verificar que falha (item I15). A CLI mostra o nível pedido em `clp-cli run --hint N`. As aulas motor, estrela-triângulo e tanque já trazem os três níveis; o painel entra em seguida. As demais seguem só com a `message`.

## Reprodutibilidade

O motor integra a planta em passos fixos e usa fluxos de ChaCha8 derivados da seed para variação física e ruído. As funções transcendentais da planta usam `libm`. O tempo real serve para cadenciar a UI e o servidor, nunca alimenta os timers. Em instantes coincidentes o motor integra o intervalo anterior, aplica os eventos na ordem do arquivo, executa o scan, avalia as asserções e registra a amostra.

A CLI verifica também instantes de evento, passos da planta, prazos e fim do roteiro entre scans. O CSV tem uma linha por instante de scan, começando em zero, com LF, ordenação estável, ponto decimal e colunas de imagem, símbolos, portas e estado físico. O [teste do forno](crates/clp-scenario/tests/lessons.rs) compara o arquivo completo por hash fixo nos dois jobs de CI, verifica a repetição da seed e a mudança com outra seed.

## Painéis acopláveis (U1)

A biblioteca é `egui_tiles` 0.18: o `egui_dock` não tem versão para o egui 0.37 e o `egui_tiles` 0.19 já exige o egui 0.38. Todos os painéis laterais e inferiores (Planta, E/S, Falhas, Tags, Propriedades, Referência cruzada, Tendências, Diagrama de bits, Observação e força, Eventos, Exercício) são abas de uma árvore de blocos que o aluno pode arrastar, reordenar e dividir lado a lado; o editor Ladder é o único bloco fixo e nunca pode ser oculto. Ocultar um painel o torna um bloco invisível, não o remove da árvore: nada desaparece, o painel volta no mesmo lugar e o layout salvo sempre contém cada painel exatamente uma vez. Minimizar é o mesmo que ocultar, com uma etiqueta na faixa "Minimizados" para trazer o painel de volta com um clique. O layout padrão reproduz o arranjo anterior (editor à esquerda, planta e abas à direita, monitores embaixo; Referência cruzada começa oculta). O layout é gravado em RON na chave `clpsim.panels.v1` do armazenamento do eframe (arquivo `layout.ron` na pasta de configuração no desktop e `localStorage` na web); a memória geral do egui continua sem persistência, para não mudar outros comportamentos. Ao ler, um layout ilegível, de outra versão, com editor duplicado ou ausente volta ao padrão, e um layout que só não conhece algum painel recebe esse painel de volta oculto. Abrir um projeto antigo mantém o layout do aluno. Atalhos, conforme o inventário da U0: Ctrl+1 Planta, Ctrl+3 Tags, Ctrl+4 Propriedades, Ctrl+5 Observação e força, Ctrl+6 Tendências, Ctrl+7 Diagrama de bits, Ctrl+8 Diagnósticos (janela, não painel acoplável), Ctrl+9 Eventos; Ctrl+2 fica reservado para a paleta de instruções. "Restaurar layout padrão" fica em Exibir → Painéis e na paleta de comandos.

## Estacionamento com vagas

A planta `parking` é nova porque todas as portas precisam de ligação e nenhuma planta existente tem cancelas. Os carros chegam e saem num cronograma fixo no tempo virtual (um a cada 2 s na entrada, um a cada 14 s na saída), então a variação entre execuções vem só da seed e o aluno só precisa reagir aos sensores. O modelo lê apenas as saídas `entry_arm`, `exit_arm` e `full_sign`: um carro só passa pela cancela depois que ela sobe, e se a cancela de entrada abrir com o estacionamento cheio o estado `overflow` trava em verdadeiro, que é o erro que o cenário aponta. O contador do aluno é um CTUD com `PV = 4`: a entrada conta pela borda de subida do laço de entrada e a saída desconta, e `Q` (CV >= PV) vira a placa LOTADO. A ocupação real (`cars`, `free`) fica no estado físico para as asserções e para o desenho; a placa e as cancelas vêm só das saídas do programa.

## Painel de comando

A planta `panel` é nova porque toda porta precisa de ligação, e acrescentar portas à `motor` quebraria cenários, projetos salvos e o mapa Modbus existentes. O botão cogumelo de emergência é o contato NF `estop`, que vale verdadeiro quando solto. Pressioná-lo o trava em falso e só um novo clique o destrava, pois o controle é mantido, como `permit`. A seletora Manual-0-Auto usa dois controles mantidos, `sel_manual` e `sel_auto`, e a posição 0 deixa ambos falsos. O modelo físico não lê os controles. Intertravamento, selo, jog, sinaleiros e buzina ficam no programa Ladder do aluno. A buzina pisca com `$CLK2`, e as ondas do desenho usam só o tempo virtual.

## Barra superior e botões didáticos (U2/U3)

A janela tem agora oito menus (Arquivo, Editar, Exibir, Projeto, Simulação, Depurar, Aprender, Ajuda) e uma barra de ferramentas em grupos separados: Arquivo, Editar, Simulação, Depuração e Exibição. Menus, barra e Ctrl+K usam a mesma camada de comandos (`CommandAction` em `app/palette.rs`, com `EditCmd` para os comandos do editor), então nada some: todo comando segue num menu e na paleta. A aba Símbolos foi aposentada: o perfil vai para Projeto → Perfil do CLP (e para o botão do perfil na barra de estado) e a tabela de fiação virou a janela "Fiação da planta", aberta por Projeto. Os botões de pulso repetidos saíram do painel E/S (ficam no painel Planta); E/S mantém só os controles para deixar acionado (interruptores e deslizadores, como o setpoint) e a lista de velocidades perdeu "Pausa", que é o botão Pausar/Retomar. Os botões de forçamento continuam em E/S: concentrá-los em Observação e força, como pede o inventário, fica para uma etapa própria porque mexe na grade de E/S da Interface.

O RUN/STOP imita a chave de um CLP real: três posições (PROG, STOP, RUN) com LED, e o retângulo do RUN continua sendo a âncora do tutorial. A barra de estado mostra o modo com LED, o perfil, o scan e o período, o aviso âmbar "Forçamentos ativos (N)" (um clique abre Observação e força) e "Erros · Avisos" (um clique abre os diagnósticos). Abaixo de 1330 px de largura os botões perdem o texto e ficam só com o ícone desenhado por nós (`app/icons.rs`, sem logotipos de fabricantes); a dica continua dizendo nome, uma frase e atalho.

O gancho das fichas é `Workbench::open_help_card(topic)` em `app/menubar.rs`. F1 sobre um botão da barra, o botão direito ("O que é isto?") ou a dica chamam o gancho com o tópico do recurso; botões que dividem tópico (Novo/Abrir/Salvar, Desfazer/Refazer, PROG/STOP/RUN, Pausar/Retomar) guardam o botão exato para a ficha provisória (`projeto`, `historico`, `run-stop`, `pausa`, `scan`, `breakpoint`, `fases-do-scan`, `velocidade`, `tempo-virtual`, `tema`, `planta`); F1 fora da barra abre a janela de atalhos como antes. Enquanto a biblioteca de fichas (`app/cards_view.rs`, do CLP-Nucleo) não chega, `help_card_window` mostra nome, explicação e atalho do próprio botão. Projetos antigos abrem normalmente: nenhum formato de arquivo mudou.

## Bombas alternadas

A planta `pumps` é nova porque as portas precisam de ligação e nenhuma planta existente tem duas bombas com vazão própria. O poço recebe uma vazão constante e cada bomba ligada o esvazia; o modelo só lê as saídas `pump1` e `pump2`. As chaves `run1` e `run2` indicam vazão depois de cerca de meio segundo, e uma bomba comandada sem vazão é o que o programa deve tratar como falha (falha `unresponsive` ou `broken_wire` na saída). O horímetro de cada bomba (`hours1`, `hours2`, em segundos do tempo virtual) e a diferença entre eles (`gap`) ficam no estado físico, pois as expressões de asserção não fazem aritmética. O rodízio, a reserva, o travamento da falha e o reconhecimento (`ack`) ficam no Ladder do aluno. O estado `overflow` trava se o poço enche por completo, o que acontece quando nenhuma bomba assume.

## Botões de comando realistas

Nas plantas existentes, os comandos momentâneos (Partida, Parada, Pedir travessia, chamadas do elevador) aparecem como botões pulsadores redondos: verde com contato NA e vermelho com contato NF (só `stop`). É mudança apenas de desenho: as portas, os cenários, os projetos salvos e o mapa Modbus continuam iguais, e o comando segue como pulso de 180 ms. O botão afunda e escurece enquanto está acionado, seja pelo clique ou pelo valor mantido na aba E/S. A etiqueta NA/NF indica o contato físico do botão; o programa Ladder continua decidindo se lê o contato como NA ou NF. O desenho vive em `plant_view/command.rs` e a barra lateral só chama `command_button`. Os botões desenhados dentro das plantas e do painel usam o mesmo `paint_cap`, então clique no desenho e na barra lateral têm a mesma aparência e o mesmo pulso.

## Esquema elétrico gerado

`clp-cli schematic` e `clp_scenario::schematic` desenham em SVG o esquema que a fiação do cenário implica, sem entrada além do projeto: a mesma fiação dá sempre o mesmo desenho. O circuito de comando aparece em toda planta, com os dispositivos de entrada entre o +24 V e os bornes do CLP e as cargas entre os bornes de saída e o 0 V. O símbolo vem da direção e do nome da porta: botão (S), contato NF para `stop`, `estop` e `thermal`, sensor (B), transmissor analógico, bobina de contator (K), sinaleiro (H), solenoide (Y) e saída analógica (U). Os endereços saem do jeito que o perfil os escreve, e o nome do dispositivo usa a etiqueta do programa quando existe. Só as plantas com um contator `main` ganham o circuito de força trifásico (disjuntor Q1, K1, relé térmico F1 e motor); com `star` e `delta`, o desenho inclui K2 (ponto da estrela) e K3 (fechamento do triângulo, U1 com W2, V1 com U2 e W1 com V2). K1, K2 e K3 têm numeração fixa para o desenho de força bater com o de comando. É um esquema didático, não um projeto de instalação: não dimensiona condutores nem proteções.

## Planta ampliada e rótulos

A planta ampliada é uma janela flutuante do egui, com um modo de tela cheia (Esc volta à janela), e não uma janela do sistema operacional: assim ela funciona igual no navegador (WASM) e deixa o Ladder à vista para o destaque cruzado. Zoom (Ctrl + roda, botões, Ajustar) e arrasto mexem só na câmera; a simulação, os comandos e as zonas de toque são os mesmos da barra lateral. Cada sensor e atuador ligado ganha um rótulo `TAG · endereço`, azul para entrada e laranja para saída. A tag vem da tabela de tags do projeto, o endereço sai do perfil ativo e as redes do Ladder que usam o endereço vêm das mesmas referências do editor. Os equipamentos de cada planta ficam numa tabela só (`plant_view/equipment.rs`): área de toque, nome em português e posição do rótulo, escolhida à mão para não cobrir os textos do desenho. O destaque cruzado reaproveita `hovered_address`: passar o mouse num contato, numa tag ou num rótulo acende o equipamento, e passar o mouse no equipamento pinta as redes que o usam (faixa azul na grade). A planta livre (`free`) desenha e nomeia os próprios dispositivos e não recebe rótulos.

## Modo desafio

`clp_scenario::challenge` guarda desafios em `examples/challenges/<id>.toml` com a solução de referência em `<id>.ld`, empacotados como as aulas. Cada desafio aponta uma aula-base (`base`) que fornece planta, fiação, etiquetas e tempos, e começa com o programa vazio. O enunciado traz requisitos em lista; cada requisito é um cenário oculto próprio (eventos, asserções e duração) que `Challenge::grade` roda sobre o projeto do aluno, trocando só o que o requisito define. O aluno vê o texto do requisito, o instante da primeira falha e dicas em três níveis, nunca a expressão oculta. As expressões usam só `port.*`, `state.*` e `powered`, que não dependem de perfil nem de nomes de etiquetas, então o mesmo desafio vale nos cinco perfis; a conversão por área e índice (`Project::converted`) leva o projeto inicial e a solução para qualquer perfil. O teste do `semaforo` não cabe no CLIC, que tem só quatro saídas para sete lâmpadas, e o projeto inicial recusa o perfil com o erro de endereço. Estrelas, na mesma linha das aulas: 1 estrela para todos os requisitos; 2 sem bobinas duplicadas e com até uma dica; 3 sem dicas e com até `par_instructions` instruções (a solução de referência mais 2). Com erro de compilação ou fiação nenhum requisito passa. Um desafio também pode declarar `[[devices]]` no lugar de `base`: o projeto inicial é então um painel de E/S livre (L11) com esses dispositivos já ligados e com etiquetas (`add_io`), e a correção roda os requisitos sobre o painel do desafio com a fiação do aluno; fiação que falta vira erro, nunca aprovação. Os quatro desafios de painel são reversão de motor (intertravamento e botão NF), partida sequencial de três motores, alarme com reconhecimento (borda de subida e memória) e dosagem por tempo (seletora de três posições). As soluções usam só etiquetas e, quando precisam de memória, o endereço `%MX0.0`, que a conversão leva para cada perfil. A CLI `clp-cli challenge` lista, cria o projeto inicial (`--start`) e corrige um `.ld` ou `.ron` (`--program`, `--hint N`).

A tela do modo desafio (`app/challenge.rs`, menu Simulação > Desafios) lista os desafios empacotados, abre o programa em branco com `starter_in` no perfil do projeto aberto (se o perfil não comporta a planta, como o semáforo no CLIC, o projeto fica como está e a janela diz o motivo) e avalia com `grade`. O projeto é reconhecido como desafio pelo título e pelo enunciado do cenário, então um arquivo salvo continua avaliável. As dicas só aparecem depois da primeira avaliação, uma por requisito que falha, e cada nível pedido conta para as estrelas (`hints_used`). As estrelas de desafio ficam num mapa próprio em `Progress` (linhas `challenge:<id>=N` no `progress.txt`), para a contagem da trilha de aulas não mudar; arquivos antigos seguem lendo normalmente.

## Caça-falhas

`clp_scenario::hunt::Hunt` esconde uma falha na planta. A lista de suspeitas é cada par porta × falha aceito pelo modelo, em ordem estável, e o sorteio usa só um hash inteiro da seed, sem `rand`. O mesmo vale para a pontuação: parte de 1000, perde 5 por segundo virtual, 50 por forçamento novo (soltar é grátis) e 100 por resposta errada anterior, com piso de 100 para quem acerta. Acertar a porta e errar o tipo vale metade. Errar a porta vale zero. Os forçamentos só são contados se passarem por `Hunt::force`. A CLI `clp-cli hunt` pontua respostas gravadas e a interface gráfica é o item I15.

## Painel de E/S livre

A planta `free` não é um modelo físico: é uma lista de dispositivos escolhidos pelo usuário (`IoPanel`, salva no projeto como `panel`, campo opcional que some do RON quando vazio, então projetos e lições antigos abrem iguais). Cada dispositivo gera portas com a mesma regra das plantas: botão, chave, seletora e potenciômetro são comandos; lâmpada, buzina, motor e cilindro são atuadores; os fins de curso do cilindro são sensores. A seletora é "uma porta por posição" (`nome_1..nome_n`), com só uma fechada, como o contato real. O botão normalmente fechado repousa em verdadeiro e, ao apertar, vai a falso: o contato lido no Ladder é `NO`, como no chão de fábrica (examinar se fechado).

As portas têm nomes dinâmicos, mas `Port.name` é `&'static str`. Os nomes são internados num conjunto global (`Box::leak`, sem duplicar, limitado a 64 dispositivos de 24 caracteres), o que evita mexer no contrato de `Plant` usado por todas as plantas. O display numérico só existe como saída analógica (`Real`): o `Engine` aceita portas `Bool` e `Real`, e a área `Word` não é de saída. O CLIC não tem saída analógica, então não aceita display, e o erro diz isso. Motor e cilindro usam as mesmas fórmulas determinísticas (`libm::exp`) de primeira ordem (motor, constante de 0,8 s) e curso de 1 s (cilindro), com fins de curso numa faixa de 2% das pontas.

`Project::add_io` escolhe o primeiro endereço livre da área certa do perfil e cria uma tag com o nome do sinal em maiúsculas; recusa nomes que o perfil leria como endereço ou literal (`M1` no Mitsubishi, `D0`) e não altera nada em caso de erro. `remove_io` libera endereço e tag; Uma etiqueta que já exista com o nome do sinal manda: `add_io` liga o sinal ao endereço dela, ou recusa se a área não serve ou o endereço já está em uso. Sem endereços na área, o erro nomeia o perfil e a área (o CLIC não tem saídas analógicas). `rewire` troca o endereço depois de checar área, tipo e uso, grava o endereço já formatado e leva junto a etiqueta do próprio sinal quando ela apontava para o endereço antigo, para o programa continuar lendo o mesmo dispositivo. A fiação continua sendo `Project.wiring`, então esquema elétrico, Modbus, falhas e CSV funcionam sem caso especial.

Na bancada, `plant_view/free.rs` desenha os dispositivos numa grade que se ajusta ao número deles e os opera só com `Touch::Set`, sem tocar no mecanismo de `Press` do `app/process.rs`: o botão sem retenção segura o contato enquanto o ponteiro estiver pressionado e solta depois de no mínimo 120 ms de tempo virtual (ou 1 s reais, com a simulação parada), para que um clique rápido atravesse ao menos um ciclo de varredura; botão com retenção e chave alternam a cada clique; a seletora fecha só a posição clicada. A lista de botões de 180 ms de `controls()` não vale para o painel livre (esconderia a forma NA/NF e a retenção), então ela é pulada quando o projeto tem painel. `plant_view/free_editor.rs` adiciona, remove e religa dispositivos pelas mesmas funções do projeto e sugere nomes que nenhum perfil lê como endereço.

## Bibliotecas e extensibilidade

O workspace usa Rust 2024. `thiserror` define os erros das bibliotecas e `anyhow` fica no binário da CLI. A interface usa egui via eframe com Glow, `egui_plot` e o seletor `rfd` sobre portal XDG no Linux. `directories` fornece as pastas de configuração e dados. A fonte DejaVu Sans Bold acompanha a [licença](crates/clp-gui/assets/LICENSE-DejaVu.txt).

| Dependência adicional | Justificativa |
| --- | --- |
| `libm` | Funções transcendentais idênticas em todo sistema: física da planta e `EXPT` no núcleo |
| `tokio` | Executa o servidor `tokio-modbus`, temporização, sockets e encerramento por Ctrl+C |
| `time` | Formata o instante UTC obrigatório do cabeçalho PLCopen XML, isolado da simulação |
| `tempfile` | Permite substituir o arquivo de destino após completar a gravação na mesma pasta, inclusive no Windows |
| `roxmltree` | Nos testes, inspeciona conexões e variáveis do XML produzido e confere que o SVG do esquema elétrico é XML válido |
| `rumqttc` | Cliente MQTT da telemetria opcional, só com `--features mqtt` (desligado por padrão); sem TLS e sem recursos padrão, para não trazer `rustls` nem relógio de parede |
| `png` | Nos testes, codifica as capturas de tela das malhas egui renderizadas em CPU |
| `gif` | Codifica o "Compartilhar experimento" em GIF reutilizando o render egui em CPU; puro Rust, MIT/Apache-2.0 |
| `wasm-bindgen` e `wasm-bindgen-futures` | Ligam o canvas, a seleção assíncrona de arquivos e os downloads ao navegador. A feature homônima de `time` habilita o cabeçalho XML em WASM. |

Uma instrução nova implementa `Instruction` e uma fábrica registrada com `Registry::register`. Use `compile_with` e habilite o nome no TOML. O [teste de extensão](crates/clp-ladder/tests/scan.rs) exemplifica a API. A referência cruzada (`Compiled::references`) usa `Instruction::writes` para saber quais endereços a instrução grava; sem essa implementação, todos os operandos contam como leitura. Campos de timer e contador (`T0.ET`, `C0.CV`) compartilham a entrada da instância, e as redes de um FB aparecem na linha da definição. `Plc::snapshot` e `Plc::restore` guardam memória, estado das instruções, potência das redes, relógio, modo, suspensão, fase do scan e falha; instruções personalizadas com estado implementam `Instruction::snapshot`/`restore` (o padrão é sem estado). `SnapshotHistory` guarda cópias a cada N scans em um anel limitado; breakpoints e tempos ficam fora do snapshot. `Compiled::metrics` e `program_metrics` resumem o programa para avaliação (redes, instruções, contatos, bobinas, blocos, ramos paralelos, profundidade e bobinas duplicadas). Para uma nova planta, implemente `Plant`, crie um `Engine::new` e passe-o a `Simulation::with_plant`. O catálogo de modelos e o desenho na GUI servem para distribuí-la como aula.

## Cartas de equipamentos (U4c)

As cartas dos dispositivos de campo (botoeira NA/NF, emergência, chave seletora, sensores, fim de curso, boia, transmissor 4 a 20 mA, encoder, relé térmico, contator, motor, válvula, cilindro, resistência, lâmpada e buzina) ficam em `examples/cards/equipment/*.toml` e são lidas por `clp_scenario::equipment`. Elas não ampliam `Card`: uma carta de instrução tem mnemônico e cinco perfis, e um dispositivo não tem. `EquipmentCard` reaproveita `CardField`, `CardExample`, `TimingStep` e `CardValue` de `cards` e o mesmo estilo de carregamento (TOML embutido, `OnceLock`, validação ao carregar), então a tela de cartas lê os dois do mesmo jeito. Cada carta cita instruções (validadas contra `cards::find`) e plantas (validadas contra `clp_plant::PLANTS`), com `for_plant` e `for_instruction` para os atalhos. Os exemplos em Ladder são compilados e os diagramas de tempo são conferidos na simulação real. Convenção didática adotada: parada e emergência são NF (entrada 1 em repouso, contato NO no programa), para a falha de fio ser segura.

## Envase de garrafas

A planta `filling` é nova porque as portas precisam de ligação e nenhuma planta existente tem presença de garrafa sob um bico. As garrafas entram na esteira a distância fixa, então nada surge com a esteira parada, e o modelo lê apenas `belt`, `valve` e `batch`. `present` fecha quando uma garrafa está a até 4 % do comprimento da esteira do bico e `filled` quando ela chega a 95 % de enchimento. Duas travas explicam os erros do aluno: `spill` se a válvula abre sem garrafa sob o bico e `overflow` se uma garrafa recebe mais do que cabe. `empty` conta garrafas que saem da esteira sem estar cheias. A posição e o nível de cada garrafa ficam em seis posições fixas no estado (`x0..x5`, `fill0..fill5`, com x igual a -1 para posição livre), para o CSV ter sempre as mesmas colunas. O contador de lote é um CTUD do aluno, zerado por `STOP`.

## Verificação do programa (L2)

`clp_ladder::diagnose` devolve uma lista estável de `Diagnostic` com nível (`Severity::Error` bloqueia a compilação; `Severity::Warning` não bloqueia), rede opcional em índice de base zero (a mesma dos breakpoints e da referência cruzada; `None` para problemas de projeto) e mensagem em pt-BR. `Compiled::diagnostics` traz a mesma lista junto da compilação; `Compiled::warnings` continua só com os avisos antigos de bobina dupla para não mudar o que a CLI e as aulas já exibem.

Erros: endereço fora do perfil ou inválido (todos os das redes são listados, não só o primeiro), tag com nome/endereço inválido, instrução indisponível no perfil, salto JMP sem rótulo no mesmo corpo (o rótulo de uma sub-rotina ou FB não vale no programa principal), chamada CALL a sub-rotina inexistente e demais regras do compilador quando não há erro mais específico. Avisos: tag declarada e não usada pelo nome no Ladder (`Tag` e `Tag.campo` contam), leitura sem escrita, escrita sem leitura e bobina dupla. Entradas, entradas analógicas e bits de sistema não geram aviso de leitura sem escrita (são somente leitura por natureza); saídas físicas não geram aviso de escrita sem leitura (são o produto do programa); instâncias de timer e contador também não geram escrita sem leitura, porque seu estado é atualizado pelo bloco e pode ser usado como continuidade ou observado no monitor e nas asserções.

A tag é considerada usada pelo nome no programa; o uso em fiação, cenário ou asserção não entra na verificação do Ladder. `ROUND` e `CONV` exportam para PLCopen XML com o pino `IN`, como `TRUNC`.

## Mnemônicos por perfil (L3)

O diagrama continua guardando sempre os nomes internos canônicos (`NO`, `NC`, `COIL`, `MOVE`, `EQ`...), então compilador, referência cruzada, métricas, PLCopen e projetos RON não mudam. O texto Ladder ganhou API com perfil: `Diagram::parse_for_profile` e `Diagram::format_for_profile`, mais `clp_ladder::canonical_op` e `op_mnemonic` para a paleta e o editor da GUI. `Project::load`, aulas, `clp-cli check`/`export` de `.ld` e a correção de turma usam o parser do perfil.

| Interno | SLC (Allen-Bradley) | Mitsubishi FX | IEC/Siemens/Clic |
| --- | --- | --- | --- |
| NO / NC | XIC / XIO | LD / LDI | NO / NC |
| COIL | OTE | OUT | COIL |
| SET / RESET | OTL / OTU | SET / RST | SET / RESET |
| P / N | ONS / OSF | LDP / LDF | P / N |
| MOVE | MOV | MOV | MOVE |
| EQ, NE, GT, GE, LT, LE | EQU, NEQ, GRT, GEQ, LES, LEQ | canônico | canônico |
| LABEL / SUBROUTINE / CALL | LBL / SBR / JSR | canônico | canônico |

A tabela é a mesma nas duas direções e não distingue maiúsculas. Nomes canônicos e os apelidos antigos `NA`/`NF` continuam aceitos em todos os perfis, para que projetos e aulas da fase 1 abram sem conversão. Um mnemônico de outro dialeto não é traduzido fora do seu perfil e é recusado pelo validador do perfil como instrução indisponível. `ONS`/`OSF` e `LDP`/`LDF` usam os contatos de borda `P`/`N` já existentes; os comparadores do FX continuam com os nomes canônicos porque o fabricante usa contatos comparadores (`LD=`, `AND=`), que não têm equivalente direto no formato de bloco do simulador.

## Metadados e valores iniciais de tags

`Project::tag_meta` é um mapa opcional (`BTreeMap<String, TagMeta>`) com `initial` e `comment` por nome de tag, omitido na serialização quando vazio para manter compatibilidade com projetos RON antigos e com as aulas da fase 1. A conversão entre perfis preserva `tag_meta` por nome. Os valores iniciais são validados pelo tipo da área (`parse_initial_value`) e aplicados na abertura da simulação e em toda partida a frio; na partida a quente, endereços marcados em `retain` preservam o valor retido. Entradas ligadas a uma porta da planta ignoram o valor inicial (prevalece o sinal da planta), enquanto entradas não ligadas recebem o inicial na imagem de entrada. Bits de sistema (`Area::System`) recusam valor inicial tanto na edição quanto ao montar a simulação.

## Arrays (L4)

Um array é declarado no valor de uma tag, sem mudar o formato do projeto RON: `Nome = "ARRAY[a..b] OF tipo AT endereço"`. Também são aceitos `@endereço`, o prefixo `endereço: ARRAY[...]` ou `endereço ARRAY[...]`, maiúsculas/minúsculas livres, e a forma sem endereço (`ARRAY[a..b] OF tipo`), que aloca a primeira faixa livre determinística do banco do tipo, em ordem de nome da tag, desviando das tags escalares e de outros arrays. Os tipos são BOOL (área de marcas), INT (palavras), DINT (palavras duplas), REAL e TIME; com endereço explícito, a área precisa ter o mesmo tipo (inclusive E/S, que herdam a restrição de somente leitura das entradas) e a faixa toda precisa caber no perfil. O elemento `i` fica em `base.index + (i - a)`, então os limites podem ser negativos.

Operandos usam `Array[i]` ou `Array[Idx]`. O índice constante é um inteiro (aceita `INT#`/`DINT#`) e o variável é uma palavra INT ou DINT lida na execução; o índice é validado em cada acesso e, fora de `a..b`, o scan falha com `Error::ArrayIndex`: `Índice X fora dos limites do array (válidos: a..b)`, deixando o CLP em STOP com a mensagem em `Plc::fault()`. Um array sem índice é erro de compilação. Como os elementos são células comuns dos bancos de memória, snapshot/restore, retenção, forçamento de E/S, observação e asserções funcionam sem estrutura paralela. `Simulation::variable` resolve `Array[i]` e também `Array[Idx]` lendo o índice atual do CLP; a observação fora dos limites devolve o mesmo erro claro.

Na referência cruzada, índice constante aponta só o elemento certo; índice variável marca todos os elementos da faixa (escrita ou leitura) e a palavra do índice como leitura. A verificação de bobina dupla usa o mesmo critério e só acusa quando o índice constante identifica um único elemento. O trace CSV ganha uma coluna `tag.Nome[i]` por elemento de array declarado. A conversão de perfil reescreve o endereço base da declaração no dialeto do destino e recusa se a faixa não couber no perfil novo. `clp_ladder::arrays` expõe `ArrayDecl` (limites, tipo, base, `len`, `address`, `indices`) e `Compiled::arrays` entrega o mesmo mapa pronto para a GUI; `ArrayDecl::format` gera a declaração canônica com endereço explícito. A alocação automática evita apenas endereços declarados em tags, arrays e UDTs; se o Ladder usar endereços diretos fora das tags, prefira uma base explícita para não haver sobreposição.

## UDTs (L5)

`Project::udts` é um mapa opcional de tipos estruturados do usuário, omitido do RON quando vazio para não alterar projetos antigos. Cada tipo tem campos escalares BOOL, INT, DINT, REAL ou TIME em ordem de nome (mapa), por exemplo no projeto RON:

```ron
udts: {
    "Motor": (
        fields: {
            "Fault": BOOL,
            "Run": BOOL,
            "Speed": INT,
        },
    ),
},
```

O nome do tipo precisa ser um identificador que não colide com literais nem com endereços do perfil; os campos precisam ser identificadores válidos que não colidem com literais; um tipo sem campos é recusado. Uma tag de UDT é declarada no mapa de tags pelo nome do tipo (`"Motor1": "Motor"`), como as tags escalares e arrays continuam sendo strings no RON. Os campos são alocados automaticamente no banco do tipo de cada campo, em ordem de nome da tag e depois do campo, pulando tags escalares, arrays e campos já ocupados; a alocação é determinística e compartilha o mesmo espaço livre dos arrays (L4). `clp_ladder::symbols(profile, tags, udts)` devolve `Symbols { arrays, udts }`, com `UdtDecl { type_name, fields: BTreeMap<String, Address> }`; `Compiled::udts` entrega o mesmo resultado para a GUI. Um tipo escalar desconhecido na tag vira erro claro de compilação.

No Ladder o acesso é `Tag.Campo` (por exemplo `NO(Motor1.Run)`, `MOVE(50, Motor1.Speed)`), em qualquer instrução que aceite endereço, leitura ou escrita, e os campos são células comuns: snapshot/restore, retenção, observação, referência cruzada, diagnósticos, métricas e bobina dupla funcionam como em endereços escalares. `Motor1` sozinho é erro de compilação e de observação, pedindo um campo. `Simulation::variable("Motor1.Run")` observa o campo; o trace CSV ganha uma coluna `tag.Motor1.Run` por campo de cada tag de UDT. Asserções e eventos também podem usar o token qualificado. `tag_meta` aceita chaves de campo (`"Motor1.Speed": (initial: "12", ...)`) para valor inicial do campo. `compile_with_udts`, `resolve_typed`, `resolve_typed_with_index`, `diagnose_with_udts` e `program_metrics_with_udts` recebem as definições; as APIs antigas continuam equivalentes a um mapa de UDTs vazio. A conversão de perfil preserva `udts` e os nomes dos campos, realocando os campos no novo perfil e recusando se faltar banco (por exemplo REAL/DINT no CLIC).
