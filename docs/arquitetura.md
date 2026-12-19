# Arquitetura do clpsim

O editor e a CLI usam o mesmo compilador e o mesmo agendador de simulação.
A biblioteca do CLP desconhece perfis de fabricantes, sistema de arquivos, GUI e tempo de parede.

```text
perfil TOML --> clp-profiles ----+
                                 v
projeto RON --> tags + diagrama ou texto LD --> clp-ladder --> IR tipada
                    ^                                             |
                    |                                             v
  GUI (editar) -----+       eventos                    +---- clp-core ----+
  GUI (operar) -------> clp-scenario ----------------> | captura entradas |
  CLI (roteiro) -----> agenda virtual                  | processa redes   |
                             |                         | publica saidas   |
                             |                         | avanca relogio   |
                             v                         +---^-----------+--+
                         clp-plant ------ sensores --------+           |
                         passo fixo <---- atuadores + fiacao ----------+
                             |
                    amostras e assercoes --> GUI / CSV / resultado CLI
```

## Contratos

- `clp_core::Value` distingue BOOL, INT de 16 bits, DINT de 32, REAL de 32 e TIME em milissegundos. `Address { area, index }` é a chave interna. `Layout` limita os índices.
- `ProcessImage::read/write` acessa a memória tipada. `Instruction::execute(&mut self, &mut Context, bool) -> Result<bool, Error>` recebe continuidade elétrica e devolve a continuidade à direita. O contexto guarda relógio e controle de fluxo. O estado persistente de uma instrução pertence à sua instância.
- `Profile` descreve memória, dialeto, resolução, watchdog e instruções. O compilador converte o `Diagram` com `Rung`, `Element::Block`, `Element::Parallel` e `Tags` para operações executáveis. Validação e resolução de nomes antecedem RUN.
- `Plant::advance(dt_ms, actuators)` e `Plant::sensors()` usam portas nomeadas. A fiação da simulação traduz os nomes em endereços. O agendador avança em tempo inteiro e usa semente explícita.
- `Project` reúne o trabalho editável. `Scenario` define uma experiência reproduzível. Os comandos da CLI e os widgets consomem as mesmas APIs.

## Formatos

| Arquivo | Conteúdo |
| --- | --- |
| `profiles/*.toml` | nome, sintaxe, resolução em ms, watchdog em µs, lista de mnemônicos e tabela `[memory]` |
| `*.ld` | uma rede por linha, instruções em série, grupos paralelos entre chaves e comentário de rede |
| `*.ron` | estrutura do projeto, perfil, diagrama, tags, fiação e cenários |
| `examples/scenarios/*.toml` | perfil, planta, programa, seed, duração, fiação, eventos e asserções |
| `lessons/**/*.toml` | aula declarativa F5: metadados, bornes, dicas, código inicial/solução, cenários de teste com passos e `falha_msg` |
| `*.csv` | instante virtual, valores observáveis em ordem estável e fim de linha LF |

## Roteiro e critérios de aceite

Cada etapa exige formatação, compilação, Clippy sem avisos e testes em Windows MSVC e Arch Linux. A execução local em uma plataforma só fornece evidência para aquele ambiente.

| Fase | Entrega verificável |
| --- | --- |
| 0 | Sete crates, tipos e contratos, fluxo, formatos e este roteiro |
| 1 | Round-trip de LD, validação de cinco perfis, exemplo de quatro scans nos dois dialetos, CI |
| 2 | Testes temporais e de propriedades, controle de fluxo, retenção, força, watchdog e erros numéricos |
| 3 | Cada processo com cenário que passa, falhas, exercício e CSV reproduzível |
| 4 | Edição e monitoração interativas em pt-BR, projeto RON, diagnóstico, gráficos e nove vistas de processo |
| 5 | Escala e PID, servidor Modbus TCP, exportação, tutorial, capturas e medição de 1.000 redes |

## Verificação em cada fase

Na raiz, os comandos são idênticos em PowerShell e bash.

```powershell
cargo fmt --all --check
cargo build --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

```bash
cargo fmt --all --check
cargo build --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```
