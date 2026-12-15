# Entregas por fase

A [arquitetura](arquitetura.md) contém o roteiro e os comandos comuns de validação. Os números abaixo registram os testes executados no final de cada etapa em Linux x86-64. A execução local ocorreu em CachyOS, derivado do Arch. As validações em Arch puro e Windows MSVC dependem da execução do workflow de CI.

## Fase 0

- Árvore inicial em `crates/clp-{core,profiles,ladder,plant,scenario,gui,cli}/src/lib.rs` e `docs/arquitetura.md`.
- Contratos, tipos, fluxo do scan e roteiro validados com build, formatação, Clippy e 1 teste.
- A execução do programa dependia do compilador e do runtime da etapa seguinte.
- PowerShell e bash aceitam `cargo test --workspace`.

## Fase 1

- `profiles/*.toml`, `examples/programs/seal_*.ld`, `crates/clp-core/src/{runtime,memory}.rs`, `crates/clp-ladder/src/{compile,text}.rs` e `.github/workflows/ci.yml`.
- Cinco dialetos, registro de instruções, ciclo virtual, contatos, bobinas e ramos. As saídas foram 1, 1, 0, 0 em ambos os programas.
- Build, formatação, Clippy e 13 testes passaram. Os blocos temporais e numéricos ficaram para a fase 2.
- PowerShell e bash aceitam `cargo run -p clp-cli -- demo --profile mitsubishi`.

## Fase 2

- `crates/clp-core/src/instructions/`, `crates/clp-ladder/src/control.rs` e `crates/clp-ladder/tests/`.
- Timers, contadores, matemática, bits, fluxo, FBs, retenção, forçamento e watchdog. Build, formatação, Clippy e 30 testes passaram.
- A escala e o PID entraram junto com as plantas para tornar possível testar os exemplos de malha fechada.
- PowerShell e bash aceitam `cargo test -p clp-ladder --test instructions`.

## Fase 3

- `crates/clp-plant/src/models/`, `crates/clp-scenario/src/`, `examples/{programs,scenarios}/` e `crates/clp-cli/src/main.rs`.
- Nove plantas, onze roteiros, falhas, PID, projetos RON, CLI e CSV. Build, formatação, Clippy e 51 testes passaram.
- As animações e a interação direta ficaram para a bancada gráfica na fase 4.
- PowerShell e bash aceitam `cargo run -p clp-cli -- run examples/scenarios/oven.toml`.

## Fase 4

- `crates/clp-gui/src/{app,editor,grid,plant_view,platform,style}.rs`, `crates/clp-gui/src/app/` e `docs/interface.md`.
- Editor, monitor, exercício, falhas e nove desenhos animados. Build, formatação, Clippy e 56 testes passaram.
- O ambiente bloqueou o acesso ao compositor e ao X11. Os testes renderizaram os controles reais do egui em memória e simularam teclado e mouse.
- PowerShell e bash aceitam `cargo run -p clp-gui`.

## Fase 5

- `crates/clp-cli/src/modbus/`, `crates/clp-ladder/src/plcopen.rs`, `crates/clp-ladder/benches/scan.rs`, `README.md`, `DECISIONS.md` e `docs/images/`.
- Escala, PID, Modbus, conversão de perfis e exportação LD. Build, formatação, Clippy e 98 testes locais passaram. O benchmark mediu 47,6 µs por 1.000 redes.
- Os onze cenários passaram nas 56 asserções. O XSD aceitou oito exportações. Três cenários usam PID ou `$FIRST`, fora do subconjunto portátil.
- O ambiente bloqueou sockets. O teste TCP foi compilado e habilitado na CI. A execução local usou cache offline e cópias temporárias de dependências, sem alterar as fontes de registro do Cargo.lock.
- PowerShell e bash aceitam `cargo bench -p clp-ladder --bench scan` e `cargo run -p clp-cli -- serve examples/scenarios/motor.toml --play`.
