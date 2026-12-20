<div align="center">

<img src="docs/images/banner.svg" alt="clpsim — Laboratório de automação em Rust" width="100%" />

**Do primeiro contato Ladder ao diagnóstico de uma planta em movimento.**

Programe um CLP virtual, acompanhe cada scan e descubra como seu programa controla o processo.

![Rust](https://img.shields.io/badge/Rust-2024%20%C2%B7%201.95%2B-e7a66d?style=flat-square&logo=rust&logoColor=white)
![Plataformas](https://img.shields.io/badge/Plataformas-Windows%20%C2%B7%20Linux-315e78?style=flat-square)
![Interface](https://img.shields.io/badge/Interface-pt--BR-007e6d?style=flat-square)
![Modo de execução](https://img.shields.io/badge/Execu%C3%A7%C3%A3o-GUI%20%2B%20CLI-315e78?style=flat-square)

[Começar agora](#comece-em-minutos) · [Primeira aula](docs/tutorial.md) · [Modo projeto](docs/projeto.md) · [Processos disponíveis](#uma-bancada-quinze-processos) · [Referência Ladder](docs/ladder.md)

</div>

---

## Automação que você pode observar

**clpsim** é um simulador didático de CLP para estudantes e técnicos de automação. Escreva Ladder, teste a lógica em processos virtuais e investigue falhas sem precisar de hardware.

O editor mostra o fluxo de energia em tempo real. Ao lado, a planta responde aos comandos. Abaixo, tendências, estados dos bits e eventos ajudam a entender o que aconteceu e em qual instante.

![Tanque em descarga com Ladder energizado e tendência de nível](docs/images/tank.png)

<div align="center"><sub>Tanque liga-desliga em execução. O nível já atingiu 80%, a bomba desligou e a válvula está esvaziando o reservatório.</sub></div>

## Da lógica ao diagnóstico

| Programe | Experimente | Investigue |
| --- | --- | --- |
| Editor Ladder com ramos aninhados, comentários, símbolos e ícones desenhados | Quinze plantas com animação 2D, comandos clicáveis e temas claro/escuro | Sensor travado, fio rompido, valor congelado, sobrecarga e queda de energia |
| Contatos, bobinas, timers, contadores e operações numéricas | Tempo virtual, pausa, passo e pontos de parada por rede | Valores de imagem e campo, watch e forçamento de E/S |
| PID, escala analógica, sub-rotinas e blocos de função | Cenários reproduzíveis com seed e eventos programados | Tendências, diagrama de bits, CSV e asserções explicadas |

**Trilha de 19 aulas.** Escolha **Praticar** para começar com o programa em branco. Clique em **Verificar** e, se algo falhar, use **Pedir dica** para receber ajuda em etapas. A trilha guarda a melhor pontuação de cada aula. No **Caça-falhas**, investigue os sinais da planta e identifique o componente e o tipo de falha.

**Inspeção do programa.** Use **Ctrl+F** para encontrar um endereço e **Ctrl+K** para buscar um comando. Ative **Fases** para observar a leitura das entradas, a execução das redes e a publicação das saídas. Clique no gráfico para ver o Ladder naquele instante. [Conheça os controles da bancada](docs/interface.md).

**Cinco perfis didáticos.** Explore endereços e mnemônicos inspirados em IEC 61131-3, Siemens S7-1200, Allen-Bradley SLC 500 (`XIC`/`OTE`/`MOV`/`EQU`), Mitsubishi FX (`LD`/`OUT`/`RST`/`MOV`) e WEG Clic02. A conversão adapta programa, fiação, arrays, UDTs e roteiro ao perfil escolhido. Veja as [diferenças documentadas](DECISIONS.md).

## Modo projeto: crie seus próprios circuitos

Além das 19 aulas, o **clpsim** funciona como bancada livre para projetos próprios e treino no padrão da indústria. Pressione **Ctrl+N** (**Arquivo → Novo projeto…**) para começar com um programa vazio no perfil de CLP desejado, escolhendo uma das 15 plantas ou o **Painel de E/S livre**.

- **Painel de E/S livre:** monte sua bancada com botões NA/NF (com ou sem retenção), chaves, seletoras, potenciômetros (`AI`), lâmpadas, displays numéricos (`AO`), buzina, motor e cilindros com fins de curso — cada dispositivo aloca endereço e tag automaticamente e pode ser religado a qualquer momento.
- **Hardware e rack:** configure até 8 módulos de E/S (digitais e analógicos) no `.clpsim`, com consumo de barramento, endereçamento por slot, filtro de entrada digital e faixa analógica; o painel livre passa a respeitar os canais instalados. Use **Projeto → Hardware e rack…** na GUI, `clp-cli hardware` ou a API `Project::set_hardware`.
- **Alarmes em cenários e aulas:** declare `[[alarms]]` no cenário (ou `[[alarmes]]` na aula), reconheça com `ack`/`ack_all` (ou `reconhecer`/`reconhecer_todos` nos passos) e verifique estado, contagem e histórico com `alarm["Nome"].active`/`.pending`/`.history` e `alarms.*`; o `clp-cli run` mostra o resumo final dos alarmes. Veja [alarmes.toml](examples/scenarios/alarmes.toml) e a aula `alarmes`.
- **Editor Ladder completo:** arraste contatos, bobinas e blocos da paleta para a rede (inclusive criando ramos paralelos), reordene redes arrastando pelo título com **Desfazer/Refazer**, veja valores ao vivo em timers, contadores, comparadores, `MOVE` e blocos matemáticos, e use os mnemônicos nativos do perfil ativo.
- **Tags, arrays e tipos personalizados (UDTs):** gerencie nome, endereço, valor inicial e comentário em **Tags** e **Propriedades**; declare arrays (`ARRAY[a..b] OF tipo`) com índice constante ou variável e proteções de limite, além de tipos estruturados (`Motor1.Run`) salvos no `.ron` e expansíveis em **Observação e força**.
- **Diagnósticos em tempo real:** clique em **`Erros N · Avisos N`** na barra de status para listar bobinas duplicadas, tags sem uso, leituras sem escrita, saltos sem rótulo e erros de endereço/perfil, saltando direto para a rede ou linha associada.
- **8 desafios avaliados:** abra **Aprender → Desafios** (ou `clp-cli challenge`) para resolver problemas em plantas prontas e no painel livre, com cenários ocultos independentes de perfil, dicas em 3 níveis e pontuação de 1 a 3 estrelas.
- **Depuração completa:** combine passo a passo (`F10`), fases do scan (`Shift+F10`), passo depurado para entrar, pular ou sair de rotinas (`F11`, `Ctrl+F10`, `Shift+F11`), forçamento de E/S, pontos de parada (`F9`), pilha de chamadas com salto para cada quadro, watch com grupos ao vivo, tendências com viagem no tempo, referência cruzada e acompanhamento do ciclo na barra de status.

<table>
<tr>
<td width="50%"><img src="docs/images/painel-livre.png" alt="Painel de E/S livre com dispositivos ligados ao Ladder" /><p align="center"><strong>Monte sua própria bancada</strong><br /><sub>Dispositivos de campo, endereços e tags no perfil escolhido.</sub></p></td>
<td width="50%"><img src="docs/images/diagnosticos.png" alt="Painel de diagnósticos com erros, avisos e salto para a rede" /><p align="center"><strong>Valide enquanto programa</strong><br /><sub>Erros e avisos em tempo real com salto direto para a rede.</sub></p></td>
</tr>
</table>

Consulte o [guia completo do modo projeto e depuração](docs/projeto.md).

## Comece em minutos

Com Rust stable **1.95 ou mais recente**, execute os comandos na raiz do projeto.

```bash
cargo run --release --locked -p clp-gui
```

Na bancada, escolha **Partida direta**, clique em **Partida** e observe o selo manter `KM` ligado. Clique em **Parada** para interromper o circuito. O [tutorial de cinco minutos](docs/tutorial.md) leva você do primeiro comando ao exercício com verificação automática.

Para experimentar no terminal, os mesmos comandos funcionam em bash e PowerShell.

```text
cargo run --locked -p clp-cli -- demo --profile siemens
cargo run --locked -p clp-cli -- run examples/scenarios/motor.toml --no-trace
```

### Usar no navegador

Use um computador ou tablet na horizontal. A bancada precisa de **920 × 620 px** de área útil no navegador para aparecer inteira. Em janelas menores, arraste para o lado ou use as barras de rolagem para acessar os outros painéis.

Na raiz do projeto, instale o alvo WebAssembly e a versão do `wasm-bindgen-cli` que corresponde ao `Cargo.lock`. Gere a página e sirva a pasta localmente com Python 3.

```text
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130 --locked
cargo xtask web
python -m http.server 8000 --bind 127.0.0.1 --directory target/web
```

Abra [a bancada local](http://127.0.0.1:8000/) em um navegador com WebGL. Em **Arquivo**, baixe o projeto `.ron` e confira o arquivo antes de fechar a aba. Você pode reabrir o RON, importar Ladder ou um perfil TOML e exportar LD, XML e CSV. O limite de entrada e de CSV é 16 MiB. Para cenários TOML com arquivos relativos ou mais de 100 mil intervalos de simulação na exportação, use a versão desktop. A exportação de GIF está disponível no desktop. O Modbus fica na CLI.

A versão web guarda o progresso e um rascunho no armazenamento local do site. Aguarde **Rascunho salvo** antes de recarregar. Limpar os dados do site apaga ambos. Se o navegador bloquear o armazenamento ou faltar espaço, use **Ctrl+S** para baixar uma cópia do projeto. Veja [como recuperar o rascunho e quais são os limites da versão web](docs/interface.md#pratique-e-guarde-o-progresso).

<details>
<summary><strong>Instalar no Windows 10/11 · PowerShell</strong></summary>

Instale [Rust com rustup](https://www.rust-lang.org/tools/install) e as ferramentas do Visual Studio com **Desenvolvimento para desktop com C++** e o Windows SDK. Abra um novo PowerShell.

```powershell
rustup toolchain install stable-x86_64-pc-windows-msvc --component rustfmt,clippy
rustup default stable-x86_64-pc-windows-msvc
cargo build --release --locked --workspace
.\target\release\clp-gui.exe
```

Para abrir um projeto existente, use `cargo run --release -p clp-gui -- .\examples\projects\motor_fx.ron`.

</details>

<details>
<summary><strong>Instalar no Arch Linux · bash</strong></summary>

Instale as dependências gráficas e configure o Rust. O exemplo usa o portal do Plasma. Para outro desktop, consulte o backend FileChooser da sua sessão na [ArchWiki](https://wiki.archlinux.org/title/XDG_Desktop_Portal).

```bash
sudo pacman -S --needed base-devel rustup wayland libx11 libxcursor libxrandr libxi libxkbcommon libxkbcommon-x11 mesa vulkan-icd-loader xdg-desktop-portal xdg-desktop-portal-kde
rustup toolchain install stable --component rustfmt,clippy
rustup default stable
cargo build --release --locked --workspace
./target/release/clp-gui
```

A interface usa OpenGL com suporte a Wayland e X11 e precisa de uma sessão gráfica. Para abrir uma aula diretamente, use `cargo run --release -p clp-gui -- examples/scenarios/oven.toml`.

</details>

## Uma bancada, quinze processos

| Processo | O que você pratica | Cenário |
| --- | --- | --- |
| **Partida direta** | Selo, permissivos, parada prioritária e sobrecarga | [Partida](examples/scenarios/motor.toml) · [Diagnóstico](examples/scenarios/diagnostic.toml) |
| **Estrela-triângulo** | Temporização e intertravamento entre contatores | [Abrir cenário](examples/scenarios/star_delta.toml) |
| **Painel de comando** | Emergência com trava, seletora Manual-0-Auto, sinaleiros e buzina | [Abrir cenário](examples/scenarios/panel.toml) |
| **Esteira de seleção** | Detecção, contagem e rejeito de peças | [Abrir cenário](examples/scenarios/conveyor.toml) |
| **Semáforo** | Sequenciamento e pedido de travessia | [Abrir cenário](examples/scenarios/traffic.toml) |
| **Tanque** | Histerese, medição analógica e controle de nível | [Liga-desliga](examples/scenarios/tank.toml) · [PID](examples/scenarios/tank_pid.toml) |
| **Cilindros pneumáticos** | Sequência A+ B+ A− B− com fins de curso | [Abrir cenário](examples/scenarios/pneumatic.toml) |
| **Elevador de três andares** | Posição, movimento e intertravamento de porta | [Abrir cenário](examples/scenarios/elevator.toml) |
| **Misturador** | Dosagem, mistura temporizada e descarga | [Abrir cenário](examples/scenarios/mixer.toml) |
| **Forno** | PID, escala e transferência entre manual e automático | [Abrir cenário](examples/scenarios/oven.toml) |
| **Portão automático** | Fechamento temporizado e reversão ao detectar um carro | [Abrir cenário](examples/scenarios/gate.toml) |
| **Estacionamento** | Contagem de entradas e saídas e indicação de lotação | [Abrir cenário](examples/scenarios/parking.toml) |
| **Bombas alternadas** | Rodízio e acionamento da reserva em caso de falha | [Abrir cenário](examples/scenarios/pumps.toml) |
| **Envase de garrafas** | Posicionamento sob o bico, enchimento e contagem | [Abrir cenário](examples/scenarios/filling.toml) |
| **Câmara fria** | Controle de temperatura, proteção do compressor e degelo | [Abrir cenário](examples/scenarios/coldroom.toml) |

<table>
<tr>
<td width="50%"><img src="docs/images/star_delta.png" alt="Estrela-triângulo com timers e diagrama de bits" /><p align="center"><strong>Veja cada transição</strong><br /><sub>Timers e contatores no mesmo eixo de tempo.</sub></p></td>
<td width="50%"><img src="docs/images/oven.png" alt="Controle PID do forno com tendência de temperatura" /><p align="center"><strong>Acompanhe a malha fechada</strong><br /><sub>Referência, temperatura e potência lado a lado.</sub></p></td>
</tr>
</table>

As capturas mostram a interface do simulador renderizada pela CPU. Veja também a [esteira em 920 × 620 com os controles em duas linhas](docs/images/conveyor.png).

## Um selo em uma linha

```text
{ NO(START) | NO(KM) } NC(STOP) NO(PERMIT) NC(THERMAL) COIL(KM) // Partida direta
```

As chaves criam o paralelo de partida e realimentação. Os contatos seguintes verificam parada, permissivo e sobrecarga antes de energizar a bobina. O [guia Ladder](docs/ladder.md) explica tipos, instruções, temporização e criação de cenários.

## Da bancada para suas ferramentas

- **Projetos RON** guardam perfil, programa, símbolos, fiação e cenários em um arquivo.
- **Ladder em texto** permite revisar e versionar a lógica com arquivos `.ld`.
- **GIF** registra até seis segundos do experimento em **Arquivo → Exportar → GIF do experimento**.
- **Esquema elétrico** gera um SVG dos circuitos de comando e força a partir da fiação.
- **Relatório de projeto** gera Markdown imprimível ou CSV com a lista completa de tags, mapa de E/S, rack e canais, alarmes, receitas e referência cruzada de leituras/escritas por degrau, sem alterar o projeto.
- **Telemetria MQTT** publica os sinais em JSON com o recurso opcional `mqtt`. O exemplo usa um servidor local na porta `1883`. A conexão não usa TLS e só aceita senha com servidor local.
- **Trace CSV** registra memória, símbolos, portas e estados físicos em ordem estável.
- **Modbus TCP** expõe o CLP virtual para uma IHM ou SCADA, com porta padrão `5020` e escrita opcional.
- **EtherNet/IP** expõe as tags do projeto por mensagens explícitas CIP em TCP/UDP `44818`, escuta local `127.0.0.1` por padrão, escrita opcional com `--write` e limites de conexões, sessões e taxa. O [mapa de tags e limites](docs/interoperabilidade.md) fica no guia de interoperabilidade.
- **OPC UA** expõe as tags escalares do projeto em `opc.tcp://127.0.0.1:4840` com `SecurityPolicy#None` e identidade anônima, para clientes OPC UA de laboratório; leitura, assinaturas com `DataChange`/keep-alive/`Republish` e modificação de assinaturas/monitored items, leitura por polling e escrita opcional com `--write` (saídas e sensores da planta protegidos), escuta local por padrão e limites de conexões, sessões, assinaturas, monitored items, fila de `Publish`, tamanho e taxa. Veja o [subconjunto suportado e o espaço de endereços](docs/interoperabilidade.md).
- **Sintonia assistida de PID** roda um teste de degrau ou relé nas plantas `oven` e `tank` e sugere `Kp`, `Ki`, `Kd` com a faixa de PV e saída em que valem, sem alterar o bloco `PID`.
- **Data/hora determinística** lê o relógio virtual em UTC com `RTC` (campos INT/DINT e carimbo TIME) e acerta a data/hora com `SET_RTC`, que valida o calendário; o acerto fica na simulação em memória e não é salvo no projeto.
- **PLCopen XML** exporta o subconjunto LD suportado. Instruções sem tradução portátil geram diagnóstico. Consulte o [escopo e o mapa de registradores](docs/interoperabilidade.md).

<details>
<summary><strong>Comandos da CLI · bash e PowerShell</strong></summary>

```text
cargo run -p clp-cli -- check examples/programs/seal_siemens.ld --profile siemens
cargo run -p clp-cli -- run examples/scenarios/tank.toml --trace tanque.csv
cargo run -p clp-cli -- convert examples/scenarios/motor.toml --profile mitsubishi -o motor.ron
cargo run -p clp-cli -- run motor.ron --no-trace
cargo run -p clp-cli -- export motor.ron -o motor.xml
cargo run -p clp-cli -- schematic examples/scenarios/star_delta.toml -o esquema.svg
cargo run -p clp-cli -- hunt examples/scenarios/motor.toml --seed 7
cargo run -p clp-cli -- challenge
cargo run -p clp-cli -- challenge partida_direta --profile slc --start desafio.ron
cargo run -p clp-cli -- challenge partida_direta --profile slc --program solucao.ld --hint 1
cargo run -p clp-cli -- grade entregas --scenario motor -o notas.csv
cargo run -p clp-cli -- recipe examples/projects/misturador_receitas.clpsim
cargo run -p clp-cli -- recipe examples/projects/misturador_receitas.clpsim --apply "Lote longo" -o saida.clpsim
cargo run -p clp-cli -- hardware --catalog
cargo run -p clp-cli -- hardware examples/projects/misturador_rack.clpsim
cargo run -p clp-cli -- hardware examples/projects/misturador_receitas.clpsim --rack "Rack da bancada" --module 1:di8 --module 2:do4 --channel 1:2:filter=10 -o saida.clpsim
cargo run -p clp-cli -- report examples/projects/misturador_rack.clpsim
cargo run -p clp-cli -- report examples/projects/misturador_rack.clpsim --format csv -o relatorio.csv
cargo run -p clp-cli --features mqtt -- telemetry examples/scenarios/tank.toml --play
cargo run -p clp-cli -- serve examples/scenarios/motor.toml --port 5020 --play
cargo run -p clp-cli -- enip examples/scenarios/motor.toml --write --play
cargo run -p clp-cli -- opcua examples/scenarios/motor.toml --write --play
cargo run -p clp-cli -- pid-tune examples/scenarios/oven.toml
```

O exemplo de `grade` usa uma pasta `entregas` com um programa `.ld` por aluno. O `report` aceita `--format md` (padrão) ou `--format csv` e, com `-o`, grava o relatório sem modificar o projeto. Para responder ao desafio de `hunt`, repita o comando com a mesma seed e acrescente `--answer porta:falha`.

`run` retorna erro quando alguma asserção falha. `serve`, `enip` e `opcua` permanecem ativos até Ctrl+C. Use `--write` para permitir escrita nos comandos e na memória do usuário. Cada servidor inicia uma simulação independente da janela gráfica. O `enip` usa TCP/UDP `44818` e só escuta fora de `127.0.0.1` com `--bind` explícito; o `opcua` usa `4840`, é somente leitura por padrão, aceita escrita com `--write` (saídas e sensores da planta continuam protegidos) e aceita `--bind` explícito para laboratório. O `pid-tune` é offline: imprime os ganhos sugeridos e a faixa de validade sem modificar o projeto; o [guia Ladder](docs/ladder.md) detalha os métodos de degrau e relé.

</details>

## Construído para observar e reproduzir

**A suíte de testes do workspace** cobre instruções, diagnósticos, mnemônicos nos 5 perfis, arrays, UDTs, painel livre, desafios, compatibilidade de projetos antigos, snapshots e interação com a interface (veja o comando em *Reproduzir as verificações*). Os **19 cenários** (114 asserções) e os **8 desafios** passam nos perfis compatíveis. O relógio virtual, a seed e o passo fixo tornam os experimentos reproduzíveis.

O benchmark Criterion mediu **47,6 µs por scan de 1.000 redes de selo**, abaixo da meta de 1 ms, em Ryzen 5 5600, Linux x86-64 e Rust 1.100.1. A medição usa 50 amostras e inclui captura, execução e publicação das saídas. Veja o [benchmark](crates/clp-ladder/benches/scan.rs).

A [CI](.github/workflows/ci.yml) executa as verificações no Windows MSVC e no Arch Linux e compila a interface para WebAssembly. A suíte com todos os recursos inclui testes de comunicação local e de interação com a interface.

<details>
<summary><strong>Reproduzir as verificações</strong></summary>

```text
cargo fmt --all --check
cargo build --workspace --locked
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --all-features --locked
cargo test -p clp-cli --locked --features loopback-tests tcp_roundtrip
cargo bench -p clp-ladder --bench scan --locked
```

O teste `tcp_roundtrip` precisa abrir uma porta TCP local. Os testes de interface executam o egui em memória e simulam mouse e teclado.

</details>

## Explore o projeto

| Para começar | Para aprofundar |
| --- | --- |
| [Primeira aula](docs/tutorial.md) | [Arquitetura e fluxo de dados](docs/arquitetura.md) |
| [Modo projeto e depuração](docs/projeto.md) | [Decisões e diferenças dos perfis](DECISIONS.md) |
| [Ladder, instruções e cenários](docs/ladder.md) | [Entregas por fase](docs/fases.md) |
| [Modbus TCP, EtherNet/IP, OPC UA e PLCopen XML](docs/interoperabilidade.md) | [Desenho da interface](docs/interface.md) |
| [Projeto Mitsubishi pronto para abrir](examples/projects/motor_fx.ron) | |

O workspace separa execução, compilação, perfis, processos, cenários, interface e CLI em sete crates. Para adicionar instruções e plantas, consulte os pontos de extensão em [DECISIONS.md](DECISIONS.md).

---

<div align="center">
<sub>Um laboratório para entender a lógica, enxergar o processo e aprender com a falha.</sub>
</div>
