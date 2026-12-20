# Modo projeto e depuração

Além da trilha de 19 aulas guiadas, o **clpsim** permite criar projetos próprios do zero, escolher qualquer um dos cinco perfis de CLP, montar uma bancada de entradas e saídas sob medida, organizar dados com arrays e tipos personalizados (UDTs), validar o programa em tempo real e depurar cada scan como em um ambiente industrial.

Projetos criados no modo livre ficam separados da trilha de aulas: eles não trazem eventos nem asserções prontas e não alteram o progresso das lições. Arquivos `.ron` e `.ld` salvos antes da fase 2 continuam abrindo e compilando sem conversão obrigatória.

---

## Criar um novo projeto (`Ctrl+N`)

Abra **Arquivo → Novo projeto…** ou pressione **Ctrl+N** (também disponível pela paleta de comandos **Ctrl+K**). O assistente pede três escolhas:

1. **Nome do projeto** — identifica a bancada na janela e no arquivo `.ron`.
2. **Perfil do CLP** — **Genérico IEC 61131-3**, **Siemens S7-1200**, **Allen-Bradley SLC 500**, **Mitsubishi FX** ou **WEG Clic02**. O mesmo projeto pode ser convertido entre perfis depois por **Projeto → Perfil do CLP** ou pela paleta de comandos (**Ctrl+K** → *Converter perfil: …*).
3. **Planta ou painel** — escolha **Painel de E/S livre** para montar seus próprios dispositivos ou qualquer uma das **15 plantas prontas** com fiação e tags geradas automaticamente. Se o perfil escolhido não tiver portas suficientes para a planta (por exemplo, saídas analógicas no WEG Clic02), o assistente avisa na hora e impede criar um projeto inconsistente.

![Assistente Novo projeto com escolha de perfil e painel livre](images/novo-projeto.png)

Use **Ctrl+S** para salvar o projeto completo em um arquivo `.ron` (perfil, programa Ladder, tags, metadados, UDTs, fiação e painel de dispositivos). Para compartilhar ou versionar apenas a lógica, use **Arquivo → Exportar → Programa .ld…** ou **Importar programa .ld…**.

---

## Painel de E/S livre

Quando você escolhe **Painel de E/S livre**, a aba **Planta** exibe uma bancada editável onde você adiciona, remove e religa dispositivos de campo diretamente:

| Dispositivo | Direção | Sinais e comportamento |
| --- | --- | --- |
| **Botão NA / NF** | Entrada digital | Momentâneo (segura enquanto pressionado, com pulso mínimo de 120 ms) ou com retenção. O sinal do botão NF repousa em `true` e abre ao clicar, portanto é lido no Ladder como contato `NO` (examinar se fechado), como em campo. |
| **Chave** | Entrada digital | Alterna ligado/desligado a cada clique. |
| **Seletora** | Entradas digitais | De 2 a 6 posições (`nome_1`..`nome_n`), com exatamente um contato fechado por vez. |
| **Potenciômetro** | Entrada analógica (`AI`) | Controle deslizante contínuo em `REAL`. |
| **Lâmpada** e **Buzina** | Saída digital | Indicação visual e sonora ligada diretamente à bobina de saída. |
| **Display numérico** | Saída analógica (`AO`) | Exibe valor `REAL` (indisponível no WEG Clic02, que não possui saídas analógicas). |
| **Motor** | Saída digital | Modelo de primeira ordem determinístico com velocidade visível. |
| **Cilindro simples** | Saída digital + sensores | Curso determinístico de 1 s com opção de fins de curso recuado (`_ret`) e avançado (`_ext`). |

![Painel de E/S livre em execução com dispositivos ligados ao Ladder](images/painel-livre.png)

Ao adicionar um dispositivo, o simulador aloca o primeiro endereço livre da área correta do perfil e cria uma tag com o nome do sinal em maiúsculas. Se você religar um dispositivo para outro endereço, a tag homônima acompanha a mudança automaticamente; ao remover o dispositivo, endereço e tag voltam a ficar livres. Fiação, falhas, esquema elétrico SVG, Modbus TCP, EtherNet/IP, OPC UA (leitura por padrão e escrita opcional com `--write`, com saídas e sensores da planta protegidos) e trace CSV funcionam no painel livre do mesmo jeito que nas plantas prontas.

---

## Editor Ladder visual, mnemônicos e valores ao vivo

O editor combina construção visual com edição rápida em texto:

- **Arrastar da paleta e reordenar redes:** arraste qualquer contato, bobina ou **+ Bloco** direto para a grade. A prévia indica inserção **Antes**, **Depois** ou em **Novo ramo** paralelo. Para reordenar redes inteiras, arraste pelo cabeçalho da rede. **Desfazer** (`Ctrl+Z`) e **Refazer** (`Ctrl+Y`) cobrem todas as operações estruturais.
- **Painel Propriedades:** na aba lateral **Propriedades**, edite a instrução, operandos, preset e comentário da rede do bloco selecionado. Ao digitar uma tag que ainda não existe, o painel oferece criá-la na hora sugerindo o próximo endereço livre compatível com a instrução e o operando.
- **Valores ao vivo em todos os blocos:** em modo **RUN**, os timers (`TON`, `TOF`, `TP`, `RTO`, `TONR`) e contadores (`CTU`, `CTD`, `CTUD`) desenham barra de progresso `ET/PT` e `CV/PV`, enquanto comparadores, `MOVE`, blocos matemáticos, conversões (`CONV`, `ROUND`, `TRUNC`), funções (`LIMIT`, `MIN`, `MAX`, `SEL`, `SQRT`, `EXPT`) e operações de bit em palavra (`TEST_BIT`, `SET_BIT`, `RESET_BIT`, `OUT_BIT`) mostram seus valores atuais diretamente no bloco. O fluxo de energia acende em verde os fios condutores e a corrente animada avança até o ponto em que o caminho abre; o trilho esquerdo fica verde na rede visitada e o direito só acende quando a rede fecha o caminho, com um leve realce na faixa da rede energizada.
- **Mnemônicos por perfil:** a paleta, os blocos na grade, os tooltips, o diálogo de bloco, o painel **Propriedades**, a busca (**Ctrl+F** e **Ctrl+K**), a aba **Texto** e a exportação `.ld` exibem e aceitam os mnemônicos do perfil ativo, mantendo a mesma semântica interna:

| Interno (IEC / Siemens / Clic) | Allen-Bradley SLC 500 | Mitsubishi FX |
| --- | --- | --- |
| `NO` / `NC` | `XIC` / `XIO` | `LD` / `LDI` |
| `COIL` | `OTE` | `OUT` |
| `SET` / `RESET` | `OTL` / `OTU` | `SET` / `RST` |
| `P` / `N` | `ONS` / `OSF` | `LDP` / `LDF` |
| `MOVE` | `MOV` | `MOV` |
| `EQ`, `NE`, `GT`, `GE`, `LT`, `LE` | `EQU`, `NEQ`, `GRT`, `GEQ`, `LES`, `LEQ` | canônico |
| `LABEL` / `SUBROUTINE` / `CALL` | `LBL` / `SBR` / `JSR` | canônico |

Nomes canônicos (e os apelidos legados `NA`/`NF`) continuam aceitos em todos os perfis para preservar compatibilidade com arquivos antigos. Veja todos os detalhes em [DECISIONS.md](../DECISIONS.md).

![Grade Ladder em execução com valores ao vivo nos blocos e condução nos fios](images/valores-ao-vivo.png)

---

## Tags, metadados, arrays e tipos personalizados (UDTs)

A aba lateral **Tags** centraliza a tabela de símbolos do projeto (nome, tipo, endereço, valor inicial, comentário e valor ao vivo) e traz editores dedicados para **arrays** e **tipos personalizados**:

### Metadados e valores iniciais

Cada tag (ou campo de UDT, como `Motor1.Speed`) aceita um **valor inicial** e um **comentário**. Os valores iniciais são aplicados ao abrir a simulação, na **partida a frio**, ao passar de STOP para RUN (inclusive pelo **Passo** saindo de STOP), na **partida a quente** e quando a energia volta depois de uma queda (em RUN, STOP ou PROGRAM, sem rodar scan); a única exceção são os endereços listados em `retain`, que mantêm o valor retido (exceto na partida a frio). Entradas ligadas a uma porta física continuam obedecendo ao sinal da planta, e bits de sistema não aceitam valor inicial.

### Arrays

Declare um array no valor de uma tag usando a notação `ARRAY[a..b] OF tipo` (alocação automática na primeira faixa livre do banco) ou com base explícita:

```text
Amostras = "ARRAY[0..3] OF INT"
Saidas   = "ARRAY[0..3] OF BOOL AT %QX0.0"
```

- Tipos suportados: `BOOL`, `INT`, `DINT`, `REAL` e `TIME` (os limites podem incluir índices negativos).
- No Ladder, use índice constante (`Amostras[0]`) ou variável `INT`/`DINT` (`Amostras[Idx]`).
- Em execução, todo índice é verificado: acessar fora de `a..b` interrompe o scan com erro claro (`Índice X fora dos limites do array (válidos: a..b)`) e coloca o CLP em `STOP`.

### Tipos personalizados (UDTs)

Na seção de tipos personalizados da aba **Tags**, crie estruturas reutilizáveis combinando campos `BOOL`, `INT`, `DINT`, `REAL` e `TIME` (por exemplo, um tipo `Motor` com os campos `Run`, `Fault` e `Speed`) e declare tags com esse tipo (`Motor1 = "Motor"`).

- Os campos são alocados automaticamente de forma determinística no banco de cada tipo, sem sobrepor tags escalares nem arrays.
- No Ladder, referencie campos como `Motor1.Run` ou `MOVE(50, Motor1.Speed)`.
- Tanto arrays quanto UDTs podem ser expandidos como grupos ao vivo em **Observação e força**, aparecem nas colunas do trace CSV (`tag.Amostras[0]`, `tag.Motor1.Run`) e acompanham a conversão de perfil (desde que o perfil de destino possua os bancos necessários).

![Painel de Tags com arrays e UDTs expandidos e Observação ao vivo](images/tags-observacao.png)

---

## Painel de diagnósticos

A barra de status exibe continuamente o indicador clicável **`Erros N · Avisos N`**. Clicar nele ou pressionar **Ctrl+8** alterna o painel acoplável **Diagnósticos**, que analisa o programa em segundo plano sem travar a digitação:

- **Erros** (bloqueiam a compilação): sintaxe Ladder, endereço inválido ou fora do perfil, tag não declarada (a mensagem nomeia a tag, aponta a rede e sugere declará-la), tag/campo/tipo desconhecido, instrução indisponível no perfil, `JMP` sem rótulo no mesmo corpo e `CALL` para sub-rotina inexistente.
- **Avisos** (não bloqueiam, mas apontam riscos comuns): **bobina duplicada** no mesmo endereço, **tag declarada sem uso**, endereço **lido e nunca escrito** e endereço **escrito e nunca lido** (respeitando entradas somente leitura, saídas físicas e instâncias de timer/contador).

Clicar em um item associado a uma rede ou linha leva diretamente à rede correspondente na aba **Ladder** ou posiciona o cursor na linha exata da aba **Texto**; avisos globais sem rede ou linha definida (como uma tag sem uso) apenas ficam destacados no painel.

![Diagnósticos com erros, avisos e salto para a rede](images/diagnosticos.png)

---

## Modo desafio

Para treinar sem gabarito visível, abra **Aprender → Desafios**. Cada desafio entrega o enunciado, a lista de requisitos e um projeto com o programa em branco no perfil atualmente aberto. Ao clicar em **Avaliar**, o simulador executa cenários ocultos independentes de perfil e de nomes de tags, informando quais requisitos passaram, o instante da primeira falha e liberando **dicas progressivas** em três níveis para cada requisito pendente.

| Desafio | Bancada | Foco técnico |
| --- | --- | --- |
| **Partida direta de motor** (`partida_direta`) | Planta `motor` | Selo, permissivos, parada prioritária e sobrecarga |
| **Partida estrela-triângulo** (`estrela_triangulo`) | Planta `star_delta` | Temporização de comutação e intertravamento |
| **Cruzamento com pedestre** (`semaforo`) | Planta `traffic` | Sequenciamento e pedido de travessia (não cabe no CLIC) |
| **Esteira com contagem** (`esteira_contagem`) | Planta `conveyor` | Detecção, contagem e rejeito de peças |
| **Reversão de motor** (`reversao`) | Painel livre | Intertravamento horário/anti-horário e botão NF |
| **Partida sequencial de três motores** (`partida_sequencial`) | Painel livre | Dois atrasos encadeados e parada com reset |
| **Alarme com reconhecimento** (`alarme_reconhecimento`) | Painel livre | Borda de subida, memória de alarme e silenciamento da buzina |
| **Dosagem por tempo** (`dosagem_tempo`) | Painel livre | Seletora de 3 posições, tempos distintos e parada imediata |

**Estrelas:** 1 estrela por cumprir todos os requisitos; 2 estrelas sem bobinas duplicadas e com até 1 dica; 3 estrelas sem dicas e dentro do orçamento de instruções do desafio. As estrelas dos desafios são salvas separadamente da trilha de aulas.

![Tela do modo desafio com lista, requisitos avaliados, dicas e estrelas](images/desafios.png)

Os mesmos desafios também rodam pelo terminal:

```text
cargo run -p clp-cli -- challenge
cargo run -p clp-cli -- challenge partida_direta --profile slc --start desafio.ron
cargo run -p clp-cli -- challenge partida_direta --profile slc --program solucao.ld --hint 1
```

---

## Bornes 24 V e intertravamento por hardware

Cada planta do `clp-plant` passa por uma régua de bornes 24 V entre o processo e o CLP. A régua tem fonte `+24 V` e retorno `0 V`; cada entrada tem um dispositivo de campo com contato físico NA ou NF (botoeira pulsante, emergência com trava NF, seletora, fim de curso, sensor PNP ou NPN, contato auxiliar de contator ou relé térmico). Cada saída energiza uma bobina, sinaleiro, buzina, solenoide ou atuador analógico.

Nas entradas de contato, o valor de comando da planta é a posição do dispositivo (repouso/acionado); a régua converte essa posição no estado elétrico conforme o contato físico. Um contato NF em repouso fecha e energiza o borne com 24 V e, acionado, abre e cai a 0 V. Trocar o contato NA/NF com `Engine::configure_terminal` inverte o campo na mesma posição do dispositivo.

As falhas de borne podem ser injetadas por `Engine::inject_terminal` ou pelo cenário com os nomes `open_circuit` (fio rompido, também aceito como `broken_wire`), `short_to_24v` e `stuck_sensor` (também aceito como `frozen`); `normal` limpa a falha. Elas reaproveitam o sistema de falhas existente (`Fault::ShortTo24V` foi adicionado sem mudar os nomes antigos). Em particular, a emergência NF fica em 24 V em repouso e o Ladder usa contato **NA**; romper o fio do borne derruba a entrada e desliga o motor com segurança. O cenário [`examples/scenarios/bornes_emergencia.toml`](../examples/scenarios/bornes_emergencia.toml) exercita esse caminho.

O intertravamento por hardware liga o contato NF físico de um contator em série com a bobina de outro. Em um cenário, declare:

```toml
[[interlocks]]
coil = "star"
series_nc = "delta"
```

Com isso, enquanto a bobina `delta` estiver energizada, a saída `star` não fecha mesmo que o CLP a comande. O estado para desenhar o painel de bornes é exposto por `Engine::terminal_state()` (`TerminalStripState`): tensão da fonte e de cada borne, fio energizado, contato físico fechado, intertravamento bloqueado e falha ativa, com o dispositivo e o contato de cada terminal.

---

## Online/offline, comparação e download

O projeto do editor é o **projeto offline**; o CLP executa o **projeto da máquina**, que é o último carregado ou baixado. No modo **Online** (padrão), uma edição válida entra no CLP em RUN ou na recompilação, mantendo o comportamento anterior. No modo **Offline**, as edições ficam apenas no editor e o CLP segue rodando o projeto carregado, inclusive em RUN; o download é a etapa explícita para transferir o projeto local ao CLP.

O selo **Online/Offline** da barra de status, o menu **Projeto** e a paleta **Ctrl+K** alternam o modo e abrem a janela **Online/offline e comparação**. A janela mostra o projeto que está no CLP, o resumo e a lista determinística de diferenças entre o editor e a máquina (perfil, planta, hardware, fiação, painel, programa rede a rede, texto estruturado, POUs, tags, metadados, UDTs, receitas, cenários, desafio e alarmes). **Baixar para o CLP** exige o CLP em STOP ou PROGRAM e recomeça a simulação com relógio e forçamentos zerados; em RUN o download é recusado com aviso e diagnóstico `DOWNLOAD_REFUSED`. **Carregar do CLP** substitui o projeto do editor pelo projeto da máquina sem reiniciar o CLP e deixa o projeto marcado como alterado para salvar. O runtime desktop recebe o download por `RuntimeCommand::Download`, e o download aceito registra `DOWNLOAD_ACCEPTED` no buffer de diagnóstico da CPU.

---

## Receitas de parâmetros por planta

O projeto `.clpsim` pode guardar receitas nomeadas por planta em `Project.recipes: Vec<Recipe>`, com `Recipe { name, description, plant, parameters }`, onde `parameters` associa o nome de uma tag gravável (memória ou saída, nunca entrada nem bit de sistema) ao literal no mesmo formato do valor inicial da tag (`TRUE`, `40`, `12.5`, `T#2s`). As receitas do `Project.recipes` entraram na v3 e hoje o formato está em `CLPSIM_FORMAT_VERSION = 5` (a v4 trouxe os alarmes e a v5, o hardware); arquivos v1 a v4 continuam abrindo e as receitas são omitidas quando vazias. O exemplo [`examples/projects/misturador_receitas.clpsim`](../examples/projects/misturador_receitas.clpsim) traz o misturador com duas receitas para `MIX_TIME` (`T#2s` e `T#4s`).

- **API do projeto:** `recipe(nome)`, `recipes_for_plant(planta)`, `upsert_recipe(Recipe)`, `remove_recipe(nome)` e `apply_recipe(nome)`. Aplicar valida a planta ativa, grava os literais em `tag_meta[tag].initial` preservando comentários e devolve `RecipeChange { tag, previous, value }`. `rename_tag` acompanha os nomes das tags nas receitas, e remover um dispositivo do painel livre limpa os parâmetros órfãos.
- **API da simulação:** `Simulation::apply_recipe(nome)` grava os valores diretamente nas tags do CLP (inclusive em RUN), atualiza os valores iniciais para partidas a quente/fria e sincroniza o projeto da máquina usado por upload e comparação. A receita precisa ser da planta que o CLP executa. No comparativo online/offline, mudanças em receitas aparecem na seção **Receitas**.
- **CLI:** `clp-cli recipe projeto.clpsim` lista as receitas da planta ativa; `--all` inclui outras plantas e `--apply "Nome"` aplica ao projeto e salva (ou use `-o saida.clpsim`).
- **GUI:** **Projeto → Receitas de parâmetros…** (ou `Ctrl+K` → *Receitas de parâmetros…*) abre a janela com as receitas da planta ativa, campos de nome, descrição e parâmetros (`TAG = valor` por linha) e os botões **Nova receita**, **Salvar receita**, **Remover** e **Aplicar receita**. No modo online, aplicar atualiza o projeto e grava nas tags do CLP; no modo offline, altera apenas o projeto local até o download. A janela se adapta à largura e à altura da tela (a lista de receitas e o formulário têm rolagem própria), mostra erros de validação e o resultado da aplicação na própria janela, incluindo o diff `TAG: anterior → novo`, e avisa quando não há cenário ativo.

---

## Alarmes

Alarmes são objetos do projeto (`Project.alarms`), não lâmpadas desenhadas na planta: cada alarme tem **nome**, **mensagem** ao operador, **prioridade** (`Baixa`, `Média`, `Alta` ou `Crítica`) e uma **tag booleana** que o aciona (símbolo do projeto ou endereço do perfil; tags inexistentes, não booleanas, nomes vazios/duplicados e mensagens vazias são recusados ao validar e ao carregar no CLP). O projeto aberto guarda a lista no `.clpsim`/RON (os alarmes entraram na v4 e o formato está em `CLPSIM_FORMAT_VERSION = 5` com o hardware; v1 a v4 são aceitos e a lista é omitida quando vazia); o conversor de perfil e o Renomear tag acompanham a tag do alarme.

A cada scan o gerenciador de alarmes lê as tags configuradas e aplica a mesma rotina de campo:

| Estado | Quando aparece | O que o operador vê |
| --- | --- | --- |
| **Normal** | Condição falsa e sem pendência | Nada a reconhecer |
| **Ativo** | Borda de subida da tag; ainda sem reconhecimento | Alarme soa/lista como não reconhecido |
| **Ativo · reconhecido** | Reconhecido enquanto a condição continua verdadeira | Continua ativo até a condição sumir |
| **Pendente · normalizado** | A condição sumiu antes do reconhecimento | Fica na lista até alguém reconhecer |

Reconhecer um alarme não o apaga enquanto a condição persistir; se a condição cair e voltar antes do reconhecimento, uma nova ocorrência é registrada e ele continua pendente. O **histórico** guarda até 256 eventos com o tempo virtual, alternando **Ativado**, **Reconhecido** e **Normalizado**; os mesmos eventos também entram no buffer de diagnósticos da CPU (`ALARM_ACTIVATED` como aviso, `ALARM_ACKNOWLEDGED` e `ALARM_CLEARED` como informação). Reiniciar o CLP zera os estados dos alarmes (o histórico fica); baixar um projeto recria a lista e o histórico do zero.

**Cenários, aulas e CLI:** um cenário TOML pode declarar `[[alarms]]` (ou `[[alarmes]]`) com os mesmos campos do projeto; ao carregar o cenário, a lista passa para `Project.alarms`. Eventos `ack` (com `target = "Nome"`) e `ack_all` (sem `target`; um `target` preenchido é recusado na validação) reconhecem um alarme ou todos os pendentes no runner, e as expressões aceitam `alarm["Nome"].active`/`.unacknowledged`/`.pending`/`.history` e os totais `alarms.active`/`.unacknowledged`/`.pending`/`.history`. Nas aulas declarativas, `[[alarmes]]` usa `nome`, `mensagem`, `prioridade` e `tag`; os passos aceitam `acao = "reconhecer"` com `alvo` e `acao = "reconhecer_todos"`, mantendo a leitura das aulas antigas sem o bloco de alarmes. O `clp-cli run` imprime, ao final, o resumo de alarmes (ativos, não reconhecidos, pendentes e eventos do histórico) e uma linha por alarme configurado. O exemplo é [`examples/scenarios/alarmes.toml`](../examples/scenarios/alarmes.toml) e a aula `alarmes`.

O painel acoplável **Alarmes** (menu **Depurar → Alarmes**, **Exibir → Painéis** ou **Ctrl+K**) mostra contagem de ativos e não reconhecidos, prioridade máxima pendente, a lista em linhas que quebram conforme a largura (prioridade, nome/mensagem, estado, tag e tempos de ativação/reconhecimento no relógio virtual, sempre visíveis), o histórico reverso com **Limpar histórico** (limitado a 256 eventos e sem alterar estados) e os botões **Reconhecer**, **Reconhecer todos** e **Configurar alarmes…**. A janela **Lista de alarmes** edita nome, mensagem, tag e prioridade, adiciona ou remove linhas e valida a lista ao aplicar; se a validação recusar, o erro aparece na própria janela e nada é aplicado; como altera a configuração do CLP, passar a nova lista para a máquina em execução exige STOP ou o modo offline seguido de download. Baixar ou carregar o projeto descarta a janela de edição; o painel nasce oculto, como Diagnósticos.

---

## Hardware, rack e módulos de E/S

O projeto `.clpsim` pode descrever o rack físico em `Project.hardware: Option<HardwareConfig>`, omitido quando ausente. `HardwareConfig { rack, modules: Vec<HardwareModule> }`; cada `HardwareModule { slot, model, channels: Vec<ChannelConfig> }` ocupa um slot de 1 a 8 do rack de 8 slots, e `ChannelConfig { channel, filter_ms, range }` sobrescreve os padrões do canal. O formato está em `CLPSIM_FORMAT_VERSION = 5` e lê v1 a v4 (as receitas entraram na v3, os alarmes na v4 e o hardware na v5). O exemplo [`examples/projects/misturador_rack.clpsim`](../examples/projects/misturador_rack.clpsim) traz o misturador com receitas e um rack de três módulos (8 DI, 4 DO, 4 AI) com filtro e faixa de 4–20 mA configurados.

| Módulo | Canais | Barramento | Parâmetros de canal |
| --- | ---: | ---: | --- |
| `di8` / `di16` | 8 / 16 entradas digitais | 60 / 90 mA | filtro de 1 a 100 ms (padrão 3 ms) |
| `do4` / `do8` | 4 / 8 saídas digitais | 80 / 120 mA | — |
| `ai2` / `ai4` | 2 / 4 entradas analógicas | 110 / 150 mA | faixa `0-10v`, `4-20ma` ou `0-20ma` (padrão `0-10v`) |
| `ao4` | 4 saídas analógicas | 160 mA | faixa `0-10v`, `4-20ma` ou `0-20ma` (padrão `0-10v`) |

O rack tem 8 slots e orçamento de 800 mA no barramento. Os endereços saem em ordem de slot, sequenciais por área, no dialeto do perfil ativo: por exemplo `di8` no slot 1 e outro `di8` no slot 2 ocupam `I0.0..I0.7` e `I1.0..I1.7` no perfil Siemens; `do4` no slot 2 ocupa `Q0.0..Q0.3`. Canal fora do módulo, slot repetido, filtro fora de 1–100 ms, faixa em canal digital, filtro em canal analógico, consumo acima de 800 mA ou total de canais acima da memória do perfil são recusados na validação.

- **API do projeto:** `hardware_map()` devolve `HardwareMap { rack, total_ma, slots }` com `HardwareSlot` e `HardwareChannel` resolvidos (endereço, token do perfil, filtro e faixa efetivos); `set_hardware(HardwareConfig)` valida e instala atomicamente, `clear_hardware()` remove a configuração e `hardware_capacity(area)` informa os canais disponíveis (os módulos instalados quando há rack, ou a memória total do perfil sem rack), `validate_hardware()` valida o rack e o uso de tags/fiação, e `hardware_allows(address)` diz se um endereço cabe nos canais instalados. `MODULE_CATALOG`, `module_spec(id)` e `AnalogRange` expõem o catálogo e as faixas.
- **Painel livre, formulários e cablagem:** com rack configurado, `add_io` só aloca endereços dentro dos canais instalados (e informa quando a capacidade do rack acabou) e `rewire` recusa endereços fora do rack. Na GUI, salvar/renomear tag, as sugestões de endereço e a edição de fiação também usam o limite instalado e recusam endereço fora do rack; `Simulation::with_plant` valida o hardware (cobrindo novas simulações e a fiação). Instalar um rack que não cobre tags ou fiações já existentes é recusado sem alterar o projeto. Converter o perfil valida o rack no perfil de destino, e o hot-swap recusa trocar a configuração de hardware ou mover tag/fiação para fora dos canais instalados.
- **GUI:** a janela **Hardware e rack** (`crates/clp-gui/src/app/hardware.rs`, **Projeto → Hardware e rack…** e **Ctrl+K**, `CommandAction::OpenHardware`) mostra o perfil ativo, o nome do rack, o consumo em mA, os canais instalados e um cartão por slot com modelo do catálogo, faixa de endereços, filtro dos canais digitais e faixa dos canais analógicos. **Adicionar módulo** ocupa o primeiro slot livre, **Remover** tira o módulo, **Aplicar configuração** valida e instala o rack no projeto (recusando com mensagem visível se não cobrir tags/fiação existentes) e **Remover configuração** apaga o rack. A validação aparece em texto antes de aplicar, ações desabilitadas explicam o motivo, o rodapé fica fora da rolagem do corpo e fechar com edições não aplicadas pede confirmação. Aplicar altera o hardware do projeto; em RUN, no modo online, o CLP volta para PROGRAM e o novo rack só vale no CLP depois de baixar o projeto (no modo offline, a alteração fica local até o download).
- **CLI:** `clp-cli hardware --catalog` lista o catálogo; `clp-cli hardware projeto.clpsim` mostra o rack e os endereços por slot/canal; `--module SLOT:MODELO` (repetível), `--rack NOME`, `--channel SLOT:CANAL:filter=MS` ou `range=4-20ma`, `--clear` e `-o SAIDA` gravam ou removem a configuração.
- **Online/offline:** mudanças de rack, slot, modelo ou parâmetros de canal aparecem na seção **Hardware** do comparativo.

---

## Relatório de projeto (Markdown e CSV)

O comando `clp-cli report projeto.clpsim` (ou `.ron`) gera um relatório somente leitura do projeto carregado, sem alterar o arquivo, o `.clpsim`, a GUI ou o modelo:

```text
cargo run -p clp-cli -- report examples/projects/misturador_rack.clpsim
cargo run -p clp-cli -- report examples/projects/misturador_rack.clpsim --format csv -o relatorio.csv
```

- **Formato:** `--format md` (padrão) gera Markdown imprimível; `--format csv` gera CSV com seções `[projeto]`, `[tags]`, `[membros]`, `[es]`, `[hardware]`, `[hardware_slots]`, `[hardware_canais]`, `[alarmes]`, `[receitas]`, `[receita_parametros]` e `[referencia_cruzada]`, cada uma com cabeçalho próprio. Seções opcionais sem conteúdo (membros, alarmes, receitas, hardware, parâmetros de receita) são omitidas. Sem `-o`, escreve na tela; com `-o Arquivo`, grava no arquivo respeitando a extensão do formato e sem sobrescrever o projeto.
- **Conteúdo:** cabeçalho com nome, descrição, perfil e planta ativa; tabela de tags com nome, tipo, endereço, valor inicial e comentário; tabela de membros expandidos de arrays e UDTs; mapa de E/S ligando cada porta da planta ao tipo (DI/DO/AI/AO), endereço, tag e slot/canal; rack, módulos, consumo e canais com filtro e faixa quando configurados; alarmes com prioridade, tag, endereço e mensagem; receitas de todas as plantas com seus parâmetros; e referência cruzada com os degraus Ladder (numerados a partir de 1) que leem e escrevem cada tag ou membro, mais os endereços usados pelo programa sem tag.
- **Referência cruzada:** reaproveita `clp_ladder::compile_with_udts` e `Compiled::references`, o mesmo xref do painel da GUI, incluindo instâncias internas de blocos de função. Como no painel, o xref cobre o Ladder; texto estruturado não entra.
- **CSV:** campos com vírgula, aspas ou quebra de linha usam aspas duplas e aspas internas duplicadas; textos de uma linha em célula substituem quebras de linha por espaço e o arquivo usa apenas LF. No Markdown, `|` vira `\|` e quebras de linha viram `<br>`.

---

## Ferramentas de depuração

Todas as ferramentas de depuração funcionam tanto nas aulas quanto nos projetos livres e desafios:

| Ferramenta | Onde acessar | Como usar na prática |
| --- | --- | --- |
| **Passo e fases** | **Passo** (`F10`), **Fases** e **Avançar fase** (`Shift+F10`) | Executa exatamente um scan por vez ou avança entre as 3 etapas internas (ler entradas → executar cada rede → publicar saídas), destacando divergências entre imagem interna e valor de campo. O `F10` continua concluindo um scan inteiro. |
| **Passo depurado** | **Depurar → Entrar na rotina** (`F11`), **Pular chamada** (`Ctrl+F10`) e **Sair da rotina** (`Shift+F11`) | Com o scan pausado num ponto de parada, numa fase ou em outro passo, avança uma rede respeitando a pilha: **Entrar** para antes da rotina chamada, **Pular** executa a chamada inteira e para no chamador, **Sair** roda até o retorno e para no chamador visível (na Main, conclui o scan). Invólucros transparentes de POU não param; a rede atual fica selecionada no Ladder e o passo parcial congela planta, relógio e saídas físicas até o scan completar. Também disponíveis na paleta `Ctrl+K` com o atalho ao lado; fora de pausa ficam desabilitados no menu e a paleta explica o motivo. |
| **Força de E/S** | Aba inferior **Observação e força** | Fixa entradas ou saídas em `1`/`0` ou valor analógico (`Forçar`), marca os pontos forçados em âmbar (`F`) no Ladder e no monitor, e permite remover uma força (`Liberar`) ou todas (`Liberar todas as forças`). O forçamento só fica disponível para endereços em áreas de E/S (inclusive elementos de array ligados a E/S); em memórias internas, os controles de força aparecem como `—`. Em STOP, saídas não forçadas vão a 0 no campo, mas a força de saída continua valendo: uma saída forçada mantém o valor forçado no campo e na planta, e liberar a força em STOP leva a saída a 0. A força fica numa camada separada da imagem física (`ForceLayer`), com máscara e valor para entradas e saídas: a força de entrada vale antes da lógica (`campo → força de entrada → IR`) e a de saída depois, no campo (`IR → força de saída → campo`). `Memory::physical`/`Snapshot::physical` consultam o valor físico, `effective` o valor com força, `active_forces` lista todas as ativas e `clear_forces` (em `Plc` e `Simulation`) limpa todas. A visão consolidada fica no painel **Tabela de forçamentos** (`Simulation::force_table`, com valor, estado habilitado, tempo virtual e motivo por linha), que permite habilitar/desabilitar pontos individualmente ou em conjunto, editar o motivo e limpar tudo; o aviso **Force ativo (N)** da barra de status abre esse painel. |
| **Ponto de parada** | Selecione a rede e pressione **F9** | Pausa a execução imediatamente antes da rede marcada; a planta congela no mesmo instante virtual. Use **F10** para concluir o scan ou **F9** novamente para remover. |
| **Pilha de chamadas** | Painel **Pilha de chamadas** (**Depurar → Pilha de chamadas**, **Exibir → Painéis** ou `Ctrl+K`) | Durante um breakpoint, o avanço por fases ou um passo depurado, mostra os quadros ativos da Main até a rotina interna, com nome de `SUBROUTINE`, instância de FB ou POU e redes de chamada, retorno e atual. Clique num quadro para selecionar e rolar o Ladder até a rede quando ela existe no diagrama principal; quadros de POU/ST sem rede no diagrama só mostram nome e origem. Entre scans o painel informa que não há chamada ativa. |
| **Watch (Observação)** | Aba inferior **Observação e força** | Digite qualquer endereço, tag, elemento de array (`Amostras[0]`, `Amostras[Idx]`), campo de UDT (`Motor1.Run`) ou clique em **Observar** para acompanhar tipo, imagem, campo e estado em tempo real. Arrays e UDTs podem ser expandidos como grupos. |
| **Tendência e viagem no tempo** | Abas inferiores **Tendências** e **Diagrama de bits** | Escolha sinais em **Selecionar sinais** e acompanhe curvas e bits no tempo virtual. Clicar em qualquer ponto do gráfico pausa a execução e exibe o estado exato do Ladder naquele instante (até 600 amostras salvas); clique em **Voltar ao presente** para sair da inspeção e voltar à visualização ao vivo — a execução permanece pausada até você pressionar **RUN** (`F5`) ou **Espaço**. |
| **Referência cruzada** | Tooltip na grade + clique na planta ou no sinal | Passe o mouse sobre qualquer bloco para ver em quais redes o endereço é lido e escrito e destacar o componente na planta e na legenda do gráfico. Clicar no dispositivo da planta ou no sinal do monitor salta direto para a rede correspondente. |
| **Ciclo de scan** | Barra de status (`Scan N / P ms`) | Mostra em tempo real o contador de varreduras e o período virtual configurado no projeto; falhas de watchdog ou de índice de array colocam o CLP em `STOP` com diagnóstico explícito. |

![Depuração com tendências, ciclo de scan e referência cruzada](images/tendencia.png)

---

[Voltar à apresentação](../README.md) · [Desenho da interface](interface.md) · [Referência Ladder](ladder.md) · [Decisões técnicas](../DECISIONS.md)
