Você é um engenheiro de software sênior, especialista em Rust e em automação industrial (IEC 61131-3, Ladder/LD, CLPs Siemens, Rockwell, Mitsubishi e WEG). Sua tarefa é projetar e implementar, em fases, um **simulador de CLP completo em Rust**, com nome provisório `clpsim`. Ele é para estudantes e técnicos de automação que querem programar em Ladder, testar o programa em processos virtuais e treinar diagnóstico de falhas sem hardware.

\## Ambiente e stack

\- **Multiplataforma desde a Fase 1:** Windows 10/11 (`x86_64-pc-windows-msvc`) e Arch Linux (`x86_64-unknown-linux-gnu`). Uma fase só está pronta quando compila, passa no `clippy` e passa nos testes **nos dois sistemas**.

\- Rust stable (edição 2021+). O build usa só `cargo`, sem WSL. No Arch, liste no README o comando `pacman` com as dependências de sistema da GUI (Wayland, X11, libxkbcommon, mesa/vulkan).

\- Código específico de SO só atrás de `#[cfg(target_os = ...)]`, concentrado num único módulo `platform`.

\- Caminhos com `PathBuf`, sem separador fixo no código. Pastas de config e dados via crate `directories` (`%APPDATA%` no Windows, XDG no Linux).

\- GUI com `eframe` funcionando em Wayland e X11 no Linux. Diálogos de arquivo com `rfd` usando a feature `xdg-portal`, sem depender de GTK.

\- Arquivos de projeto, perfis e cenários: o parser aceita CRLF e LF. O repositório tem `.gitattributes` com `* text=auto eol=lf`. Nomes de arquivo com caixa consistente, porque o Linux diferencia maiúsculas de minúsculas.

\- Determinismo entre sistemas: o mesmo cenário com a mesma seed gera o mesmo trace CSV no Windows e no Linux. Use o crate `libm` para funções transcendentais na simulação (`exp`, `sin` etc.), porque a libm do MSVC e a da glibc podem divergir.

\- Modbus TCP (fase final): porta padrão configurável `5020`, já que a 502 exige root no Linux.

\- Comandos de exemplo em **PowerShell e bash**. Nenhum script que só roda num sistema: se precisar de automação, use `cargo xtask` em Rust.

\- CI no GitHub Actions desde a Fase 1, com matriz `windows-latest` + job Linux rodando em container `archlinux:latest`, executando `fmt`, `clippy -D warnings` e `test`.

\- Workspace Cargo com crates separados:

  \- `clp-core`: tipos de dados, mapa de memória, ciclo de varredura, instruções e relógio virtual. Sem dependência de GUI.

  \- `clp-ladder`: modelo do diagrama (redes/rungs, elementos, ramos), validação, compilação para uma IR executável e formato texto.

  \- `clp-profiles`: modelos de CLP definidos em arquivos TOML, carregados em runtime.

  \- `clp-plant`: motor de simulação de processos, fiação entre planta e CLP, injeção de falhas.

  \- `clp-scenario`: cenários roteirizados com eventos e asserções.

  \- `clp-gui`: interface com `eframe`/`egui` + `egui_plot`.

  \- `clp-cli`: execução headless (rodar cenários, exportar trace CSV) com `clap`.

\- Crates sugeridos: `serde` + `ron`/`toml`, `thiserror`, `anyhow` (só nos binários), `tracing`, `rand_chacha`, `libm`, `directories`, `rfd`, `proptest`, `criterion`. Justifique qualquer crate a mais.

\## Requisitos funcionais

\### 1. Runtime do CLP

\- Ciclo de varredura clássico: leitura das entradas, imagem de processo, execução dos rungs (de cima para baixo, da esquerda para a direita), escrita das saídas e housekeeping.

\- Modos RUN, STOP e PROGRAM. Permitir executar um scan por vez (step), pausar e usar breakpoints por rung.

\- **Relógio virtual determinístico**: os timers usam tempo simulado, nunca o relógio do sistema. Velocidade ajustável: pausa, 0,1×, 1×, 10× e máximo.

\- Watchdog: entra em falha se o tempo de scan simulado passar do limite do perfil.

\- Partida a frio e a quente, memória retentiva configurável e simulação de queda de energia.

\- Forçamento de I/O com indicação visual. O valor forçado vence tanto o campo quanto o programa.

\- Bits de sistema: primeiro scan, sempre ON/OFF, pulsos de clock (10 Hz, 2 Hz, 1 Hz…) e flags de erro (overflow, divisão por zero).

\- Tipos BOOL, INT, DINT, REAL e TIME, com checagem de tipo na compilação.

\### 2. Instruções Ladder

\- Contatos NA, NF, borda de subida (P) e borda de descida (N).

\- Bobinas normal, negada, SET e RESET. Flip-flops SR e RS.

\- Timers IEC TON, TOF e TP, mais um timer retentivo (RTO/TONR), todos com IN, PT, Q e ET.

\- Contadores CTU, CTD e CTUD, com limites e reset.

\- Comparação: EQ, NE, GT, GE, LT, LE.

\- Matemática: ADD, SUB, MUL, DIV, MOD, NEG, ABS e MOVE. Lógica de palavra AND, OR, XOR e NOT. Deslocamento SHL, SHR, ROL e ROR.

\- Analógico: escala (NORM_X/SCALE_X ou equivalente) e bloco PID com anti-windup e modo manual/automático.

\- Estrutura: ramos paralelos aninhados, JMP/LABEL, sub-rotinas (CALL/RET) e blocos de função do usuário com instâncias.

\- As instruções ficam num registro baseado em trait. Adicionar uma instrução nova não pode exigir mudança no ciclo de varredura.

\### 3. Modelos de CLP (perfis)

Cada perfil é um arquivo TOML com: nome, quantidade de I/O digital e analógico, tamanho das áreas de memória, resolução dos timers, limite do watchdog, conjunto de instruções disponível e **sintaxe de endereçamento**. Entregar pelo menos:

\- Genérico IEC 61131-3 (`%IX0.0`, `%QX0.0`, `%MW10`)

\- Estilo Siemens S7-1200 (`I0.0`, `Q0.0`, `M0.0`, `MW10`)

\- Estilo Allen-Bradley SLC 500 (`I:0/0`, `O:0/0`, `B3:0/0`, `N7:0`, `T4:0`)

\- Estilo Mitsubishi FX (`X0`, `Y0`, `M0`, `D0`, `T0`, `C0`, com X/Y em numeração octal)

\- Estilo WEG Clic02, um CLP compacto didático com poucos I/O e conjunto reduzido de instruções

O validador deve rejeitar, com mensagem clara, endereços e instruções que o perfil não suporta. Os perfis são "inspirados em": não precisam reproduzir o fabricante 100%, mas toda diferença assumida vai para [`DECISIONS.md`](http://DECISIONS.md).

\### 4. Simulação de processos (plantas)

\- Motor de simulação com passo fixo, desacoplado do scan e determinístico com seed.

\- Fiação configurável: cada sensor e atuador da planta é ligado a um endereço do CLP, para que a mesma planta funcione com qualquer perfil.

\- Plantas mínimas, cada uma com animação 2D na GUI e um programa Ladder de exemplo:

  1\. Partida direta com selo e intertravamento

  2\. Partida estrela-triângulo

  3\. Esteira com sensores, contagem e rejeito de peças

  4\. Semáforo de cruzamento com botoeira de pedestre

  5\. Tanque com bomba, válvula, sensores de nível discretos e um sensor analógico (controle liga-desliga e PID)

  6\. Cilindros pneumáticos com fins de curso (sequência A+ B+ A- B-)

  7\. Elevador de 3 andares

  8\. Misturador por batelada (dosagem, mistura temporizada e descarga)

  9\. Forno com controle de temperatura PID

\- **Variações**: parâmetros aleatorizados por seed (vazão, tempo de curso, inércia), além de ruído e deriva nos sinais analógicos.

\- **Injeção de falhas**, em runtime e via cenário: sensor travado em 0 ou 1, sensor intermitente, fio rompido, atuador que não responde, sobrecarga térmica do motor, válvula presa e queda de energia.

\### 5. Cenários e modo exercício

\- Arquivo de cenário (RON ou TOML) com perfil, planta, fiação, programa, seed e linha do tempo de eventos. Exemplo: em `t=2s` pressiona START; em `t=10s` injeta falha no sensor de nível. Tipos de asserção:

  \- pontual (`em t=5s, Q0.0 == true`)

  \- invariante (`nunca K1 && K2 ao mesmo tempo`)

  \- de prazo (`tanque atinge 80% em até 60 s`)

\- `clp-cli run <cenario>` gera um relatório pass/fail e um trace CSV de todas as variáveis.

\- Modo exercício na GUI: enunciado, planta, programa em branco e botão "Verificar". O botão roda as asserções e explica o que falhou.

\### 6. Interface (egui)

\- Editor Ladder em grade: inserir, remover e mover elementos e ramos pelo mouse e por atalhos de teclado. Desfazer/refazer, comentários por rung e símbolos/tags (nome ↔ endereço).

\- Monitoramento online: fluxo de energia destacado nos rungs e valores ao vivo de timers, contadores e registradores.

\- Painel de I/O com botoeiras, chaves e potenciômetros clicáveis, tabela de watch/force, gráfico de tendências, diagrama de tempo dos bits e log de eventos e falhas.

\- Visualização animada da planta ao lado do Ladder.

\- Interface em português (pt-BR). Código, identificadores e comentários em inglês.

\### 7. Persistência e interoperabilidade

\- Projeto salvo em RON: perfil, programa, tags, fiação e cenários.

\- Formato texto do Ladder legível e versionável (estilo IL/STL ou DSL própria), com parser e serializador ida e volta sem perda.

\- Na fase final: servidor Modbus TCP (`tokio-modbus`) expondo I/O e registradores para SCADA/IHM externa, e exportação PLCopen XML se for viável.

\## Exemplo de comportamento esperado (vira teste de integração)

Rung "partida com selo", no perfil estilo Siemens:

    |--\[ I0.0 \]--+--\[/ I0.1 \]--( Q0.0 )--|

    |--\[ Q0.0 \]--+

I0.0 é o START (botão NA). I0.1 é o STOP: botão NA no campo, usado como contato NF no programa.

\- Scan 1: I0.0=1, I0.1=0 → Q0.0=1

\- Scan 2: I0.0=0 → Q0.0 continua 1 (selo)

\- Scan 3: I0.1=1 → Q0.0=0

\- Scan 4: I0.0=1 e I0.1=1 juntos → Q0.0=0 (o STOP prevalece)

O mesmo programa, convertido para o perfil Mitsubishi (X0, X1, Y0), precisa dar o mesmo resultado.

\## Casos de borda obrigatórios

\- Bobina dupla no mesmo endereço: o validador avisa e, em runtime, vale a última escrita.

\- Reset de timer no meio da contagem e mudança de PT com o timer rodando.

\- Overflow de contador e de INT/DINT: liga a flag de erro, sem panic.

\- Divisão por zero: liga a flag de erro, sem panic.

\- JMP para trás criando laço: o watchdog dispara.

\- Na queda de energia, os retentivos se mantêm e os não retentivos zeram.

\- Forçamento continua ativo na passagem de STOP para RUN.

\- Programa com instrução fora do perfil gera erro de validação, não de runtime.

\## Qualidade

\- Nada de `unsafe`. Nada de `unwrap()`/`expect()` em código de biblioteca. Erros com `thiserror`.

\- `cargo fmt`, `cargo clippy -- -D warnings` e `cargo test` limpos em todo o workspace.

\- Teste unitário para cada instrução, com diagrama de tempo para timers e contadores. `proptest` para contadores e aritmética. Teste de integração para cada planta com seu programa de exemplo.

\- Benchmark com `criterion`: um programa de 1.000 rungs precisa ter scan abaixo de 1 ms num desktop comum.

\- Quando a semântica de uma instrução for ambígua, siga a IEC 61131-3 e registre a decisão em [`DECISIONS.md`](http://DECISIONS.md).

\## Prioridades (em ordem)

1\. Corretude e determinismo do scan e das instruções

2\. Arquitetura extensível (instrução, perfil ou planta nova sem mexer no núcleo)

3\. Usabilidade do editor e do monitoramento

4\. Desempenho

\## Forma de entrega

Trabalhe em fases. Cada fase entrega código completo que compila, testes passando, árvore de arquivos e comandos PowerShell para rodar. Nada de `todo!()`, `unimplemented!()` ou "implemente aqui".

\- **Fase 0, Arquitetura:** traits e structs principais (assinaturas), diagrama ASCII do fluxo de dados entre scan, planta e GUI, formato dos arquivos (perfil, projeto, cenário) e roadmap com critério de aceite por fase.

\- **Fase 1, Núcleo:** memória, tipos, perfis TOML, ciclo de varredura, relógio virtual, contatos, bobinas, SET/RESET, bordas, formato texto com parser e uma CLI mínima rodando o exemplo da partida com selo.

\- **Fase 2, Instruções completas:** timers, contadores, comparação, matemática, MOVE, bits de sistema, watchdog, retentividade, forçamento, JMP, sub-rotinas e FBs.

\- **Fase 3, Plantas e cenários:** motor de simulação, fiação, as 9 plantas com programas de exemplo, variações, injeção de falhas, cenários com asserções e trace CSV.

\- **Fase 4, GUI:** editor Ladder, monitoramento online, painel de I/O, watch/force, tendências, animação das plantas e modo exercício.

\- **Fase 5, Avançado e acabamento:** PID e escala analógica, Modbus TCP, exportação, benchmarks e README com tutorial e capturas.

Se tiver acesso a terminal, rode `cargo build`, `cargo clippy` e `cargo test` ao fim de cada fase e corrija tudo antes de seguir. Não avance com testes falhando. No fim de cada fase, liste em até 5 linhas o que ficou pronto, o que ficou de fora e por quê.