# Aulas declarativas (F5)

Cada arquivo `.toml` descreve uma aula autocontida: metadados estáveis, bornes/planta, teoria e dicas em níveis, código inicial/solução e cenários de teste com asserções e `falha_msg`. O formato é lido por `clp_scenario::lesson::LessonSpec`; os passos dos cenários são compilados para o mesmo `Scenario` de eventos e asserções do runner, no relógio virtual.

```toml
[meta]
id = "01-partida-direta-selo"
titulo = "Partida direta com selo"
objetivo = "Ligar e manter o motor com um pulso em START."
nivel = "basico"
marca_padrao = "iec"
planta = "free"
linguagem = "ladder"

[teoria]
resumo = "O contato de selo mantém a bobina ligada depois de soltar o botão."
dicas = ["Observe o que acontece após soltar START.", "O contato do próprio contator deve ficar em paralelo com START."]

[[bornes]]
porta = "start"
simbolo = "START"
tipo = "pulsante"
contato_fisico = "NA"

[[bornes]]
porta = "main"
simbolo = "KM"
tipo = "motor"

[codigo_inicial]
formato = "ladder"
conteudo = "NO(START) COIL(KM)"

[solucao]
formato = "ladder"
conteudo = "{ NO(START) | NO(KM) } COIL(KM)"

[[cenarios_teste]]
nome = "Selo mantém KM"
falha_msg = "KM desligou ao soltar START; falta o ramo de selo."
duracao_ms = 1000
dicas = ["Veja se KM continua ligado depois de soltar o botão.", "Coloque NO(KM) em paralelo com NO(START)."]
passos = [
  { acao = "pressionar", alvo = "start", duracao_ms = 200 },
  { acao = "soltar", alvo = "start" },
  { acao = "avancar_tempo", ms = 300 },
  { assercao = "expressao", expr = "KM", tipo = "at", em_ms = 800 },
]
```

## Campos

- `[meta]`: `id` estável, `titulo`, `objetivo`, `nivel`, `marca_padrao` (perfil embutido), `planta` (`free` ou uma das plantas), `linguagem` (`ladder` ou `st`), opcionais `duracao` e `aula_relacionada`.
- `[teoria]`: `resumo` e `dicas` (lista em níveis, da mais vaga para a mais específica).
- `[[bornes]]`: dispositivos de campo. `porta` é a porta da planta (ou o nome do dispositivo no painel livre), `entrada`/`saida` é o endereço no perfil, `simbolo` é a tag, `tipo` é o dispositivo (`pulsante`, `trava`, `chave`, `seletora`, `sensor_pnp`, `sensor_npn`, `fim_de_curso`, `rele_termico`, `contator_auxiliar`, `transmissor`, `bobina`, `lampada`, `buzina`, `motor`, `solenoide`, `display`, `cilindro`, `atuador`), `contato_fisico` é `NA`/`NF`, `posicoes`/`travamento` valem para seletora/botoeira e `papel` é a descrição didática. Em plantas prontas, o borne liga a porta ao endereço; no painel livre, `tipo` cria o dispositivo e o endereço é alocado pelo perfil (se informado, é conferido/reaplicado). `[tags]` acrescenta etiquetas internas.
- `[[alarmes]]` (opcional): declara os alarmes do projeto da aula com `nome`, `mensagem`, `prioridade` (`baixa`, `media`, `alta` ou `critica`) e `tag` booleana (símbolo ou endereço). A lista é validada e instalada em `Project.alarms` no projeto inicial e na solução; aulas sem esse bloco continuam sendo lidas sem mudança.
- `[simulacao]`: `seed`, `scan_ms`, `step_ms` e `variation` (`spread`, `noise`, `drift_per_s`), compartilhados pelos cenários de teste.
- `[codigo_inicial]` e `[solucao]`: `formato = "ladder"` com o texto `.ld` ou `"st"` com o fonte de Texto Estruturado. Sem `[codigo_inicial]` o aluno começa com o programa em branco; sem `[solucao]` a solução é o próprio código inicial. `LessonSpec::practice_starter`/`practice_starter_in` montam o projeto da aula (planta, painel, fiação, tags e perfil) com o programa em branco para "Praticar do zero".
- `[[cenarios_teste]]`: `nome`, `falha_msg` obrigatória, `duracao_ms` (opcional se os passos a determinarem), `dicas` e `passos`.
- `passos`: cada item tem `acao` ou `assercao`.
  - Ações: `avancar_tempo` (`ms`), `pressionar`/`soltar` (`alvo`, opcional `duracao_ms`), `set`/`force` (`alvo`, `valor`), `release`, `fault` (`alvo` ou `borne`, `falha`), `clear`, `reconhecer` (`alvo` com o nome do alarme; aliases `ack`, `reconhecer_alarme`) e `reconhecer_todos` (sem alvo; aliases `ack_all`, `reconhecer_alarmes`). Nomes em inglês (`set`, `force`, `release`, `fault`, `clear`, `advance`) também são aceitos. Falhas usam nomes do `Fault` ou atalhos em português (`fio_rompido`, `curto_24v`, `sensor_travado`, `sobrecarga`, `falta_de_energia`).
  - Asserções: `assercao = "expressao"` com `expr` (linguagem de asserções do runner, incluindo `alarm["Nome"].active`/`.unacknowledged`/`.pending`/`.history` e `alarms.active`/`.unacknowledged`/`.pending`/`.history`), `tipo` (`at`, `always`, `by`), `em_ms`/`at_ms`, `mensagem` e `dicas`; ou `assercao = "saida_igual"` com `alvo` e `esperado` (booleano, inteiro ou real). Sem `tipo`/`em_ms`, a asserção vale no instante acumulado pelos passos anteriores.

Os arquivos convertidos ficam em `lessons/converted/guided/` (19 aulas, incluindo `alarmes`), `lessons/converted/challenges/` (8 desafios) e `lessons/converted/mini/` (15 mini-aulas por planta).

## Trilha F5 (`TRACK_LESSONS`)

A trilha nova fica na raiz de `lessons/`, em ordem crescente de nível e de id estável:

1. `01_partida_direta_selo` — partida direta e contato de selo (`motor`, Ladder).
2. `02_partida_direta_protecoes` — permissivo, relé térmico e nova partida (`motor`, Ladder).
3. `03_estrela_triangulo` — TON de 2 s, pausa de 300 ms e intertravamento (`star_delta`, Ladder).
4. `04_semaforo_temporizadores` — ciclo com timers e travessia de pedestre memorizada (`traffic`, Ladder).
5. `05_contador_esteira` — contadores na esteira e rejeito de peças defeituosas (`conveyor`, Ladder).
6. `06_bornes_emergencia_nf` — emergência NF em 24 V, fio rompido e nova partida (`panel`, Ladder).
7. `07_caca_falhas_bornes` — diagnosticar e corrigir a cadeia de segurança nas falhas de campo (`panel`, Ladder).
8. `08_texto_estruturado` — selo e proteções da partida direta em Texto Estruturado (`motor`, ST).

Todas têm `teoria.dicas` em níveis, `falha_msg`, código inicial que falha pelo menos um cenário, solução de referência e cenários executados no relógio virtual. `lesson::TRACK_LESSONS` é o catálogo embutido usado pela API e pelos testes.

## Validar Solução

O motor de avaliação vive em `clp_scenario::lesson` e roda cada cenário de teste no relógio virtual, reutilizando `verify`, sem relógio do sistema:

```rust
let spec = clp_scenario::lesson::find("motor").unwrap().spec()?;
let report = spec.validate_solution(&student_project)?;
// ou, contando as dicas pedidas para as estrelas:
let report = spec.validate_solution_with_hints(&student_project, hints_used)?;
```

`LessonReport` traz `lesson_id`, `scenarios` (um `ScenarioResult` por cenário), `stars` (0..=3), `hints_used`, `checks_passed`, `checks_total`, `error` e `feedback`. Cada `ScenarioResult` tem `nome`, `passed`, `falha_msg` (`Some` só quando falha, com a `falha_msg` do cenário), `nota` (0..=100, porcentagem de asserções atendidas), `checks_passed`, `checks_total`, `failed_at_ms`, `observed` (valores observados pelas asserções que falharam), `failures` (lista de `ScenarioFailure { mensagem, esperado, observado, em_ms }` por asserção reprovada) e `dicas` (as dicas do cenário em `[[cenarios_teste]].dicas`). A planta deve ser a mesma da aula; erro de compilação/fiação vira `error` no relatório e reprova todos os cenários, sem pânico. Se o projeto do aluno foi convertido para outro perfil, os cenários de teste também são convertidos para o mesmo dialeto antes de rodar. `AttemptResult::from_lesson_report(&report)` e `StudentProgress::record_lesson_validation(id, &report, at_ms)` conectam o resultado ao progresso versionado do aluno (chaves `String`).
