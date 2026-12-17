# Inventário da interface atual e mapa-alvo (U0)

Referência de auditoria: commit `f205dad` (`main`) em `crates/clp-gui/src/`.
Este documento serve como tabela de referência para a **Fase 3 · Onda 1** (`U1` painéis acopláveis e `U2` barra superior, menus e barra de status) e para a separação dos modos **Educativo** e **Industrial** (`U3`/`U5`), garantindo a regra da Fase 3: **nenhum recurso atual some sem ter um lugar único definido**.

## Como ler as tabelas

- **Onde aparece (`arquivo:linha`):** ponto exato no código da `main` (`f205dad`), relativo a `crates/clp-gui/src/`.
- **Duplicado?:** indica se a mesma ação já aparece em outro menu, botão, aba, menu de contexto ou item da paleta `Ctrl+K`.
- **Lugar único proposto (U1/U2):** define o **lugar canônico** na nova interface. A regra adotada é:
  - A **barra de menus** é o catálogo completo de comandos.
  - A **barra de ferramentas** expõe apenas atalhos de alta frequência (sem repetir controles dentro da mesma barra nem espalhar botões de configuração/aprendizado no cabeçalho).
  - **Atalhos de teclado**, **menus de contexto** e a **paleta `Ctrl+K`** continuam como acessos rápidos para o mesmo comando canônico, sem criar superfícies duplicadas.
- **Só Educativo?:**
  - **Sim:** oculto no modo Industrial (pertence a aulas, exercícios, dicas, desafios, caça-falhas ou tutorial).
  - **Não:** visível nos modos Educativo e Industrial.

---

## 1. Resumo executivo: duplicações críticas e lacunas em `f205dad`

### 1.1 Controles mais duplicados hoje

| Ação | Lugares atuais | Proposta única (U1/U2) |
| --- | --- | --- |
| **Executar (`RUN`)** | Botão `Executar` no cabeçalho (`app/toolbar.rs:249`), menu `Simulação → RUN · Executar` (`app/toolbar.rs:146`), `Ctrl+K` (`app/palette.rs:46`), `F5` (`app/toolbar.rs:978`), `Espaço` (`app/toolbar.rs:1002`) | Chave de modo `RUN/STOP/PROG` na barra (grupo Simulação) + menu `Simulação` (`F5`) |
| **Pausar** | Botão `Pausa` no cabeçalho (`app/toolbar.rs:256`), opção `Pausa` dentro do ComboBox de velocidade (`app/toolbar.rs:286`), `Ctrl+K` (`app/palette.rs:53`), `Espaço` (`app/toolbar.rs:1002`) | Botão único `Pausar/Retomar` na barra + menu `Simulação` (`Espaço`); remover `Pausa` do ComboBox de velocidade |
| **Parar (`STOP`)** | Botão `Parar` no cabeçalho (`app/toolbar.rs:272`), menu `Simulação → STOP · Parar` (`app/toolbar.rs:147`), `Ctrl+K` (`app/palette.rs:67`), `F6` (`app/toolbar.rs:981`) | Chave de modo `RUN/STOP/PROG` na barra + menu `Simulação` (`F6`) |
| **Tema (Claro/Escuro)** | Botão `Claro`/`Escuro` no cabeçalho (`app/toolbar.rs:321`), menu `Simulação → Tema` (`app/toolbar.rs:205-213`), `Ctrl+K` (`app/palette.rs:284`) | Menu `Exibir → Tema` **e** botão `Tema` no grupo Exibição da barra (decisão do PR de acabamento; saiu de `Simulação`) |
| **Scan em câmera lenta (Fases)** | Botão `Fases` no cabeçalho (`app/toolbar.rs:305`), menu `Simulação → Scan em câmera lenta` (`app/toolbar.rs:185`), `Simulação → Avançar fase` (`app/toolbar.rs:189`), faixa `Ciclo de scan` (`app/toolbar.rs:403`) | Botão `Fases` na barra (grupo Depuração) + menu `Depurar`; faixa contextual só aparece quando ativo |
| **Trilha de aulas** | Botão `Trilha` no cabeçalho (`app/toolbar.rs:339`), menu `Simulação → Trilha de aulas` (`app/toolbar.rs:170`), botão na aba `Exercício` (`app/trail.rs:276`), `Ctrl+K` (`app/palette.rs:109`) | Menu `Aprender → Trilha de aulas` (**Só Educativo**) |
| **Atalhos / Ajuda (`?`)** | Botão `?` no cabeçalho (`app/toolbar.rs:347`), menu `Arquivo → Atalhos e instruções` (`app/toolbar.rs:762`), `Ctrl+K` (`app/palette.rs:291`), `F1` (`app/toolbar.rs:993`) | Menu `Ajuda → Atalhos e instruções` (`F1`); remover `?` da barra principal (no U3 o `?` contextual abre cartas de instrução) |
| **Mostrar/Ocultar planta** | Botão `Ocultar planta` na barra de Programa (`app/edit.rs:33`), checkbox `Simulação → Mostrar planta` (`app/toolbar.rs:195`), `Ctrl+K` (`app/palette.rs:207`) | Menu `Exibir → Painéis → Planta` (`Ctrl+1`) e botão fechar/minimizar do próprio painel acoplável |
| **Ampliar a planta** | Botão `Ampliar` na aba `Planta` (`app/process.rs:39-47`), item `Simulação → Ampliar a planta` (`app/toolbar.rs:196-203`) | Botão `Ampliar` no cabeçalho do painel **Planta** (`Ctrl+1`) + menu `Exibir → Planta ampliada` (sair de `Simulação`; controles internos mantidos na janela/tela cheia) |
| **Reproduzir cenário** | Menu `Simulação → Reproduzir cenário` (`app/toolbar.rs:162`), botão na barra do Monitor (`app/monitor.rs:84`), `Ctrl+K` (`app/palette.rs:74`) | Menu `Simulação → Reproduzir cenário` (**Só Educativo**; durante a reprodução, botão `Encerrar reprodução` na barra de status ou faixa contextual) |
| **Editar / criar tags e UDTs** | Aba `Símbolos` (`app/edit.rs:530-616`), painel `Tags` (`app/inspector.rs:590-1049`), seção colapsável em `Propriedades` (`app/inspector.rs:1533-1535`) | Painel acoplável único **Tags** (`Ctrl+3`); remover formulário completo de `Propriedades` e aposentar a aba `Símbolos` |
| **Controles da planta e força de E/S** | Botões da planta em `Planta` (`app/process.rs:55`) e repetidos em `E/S` (`app/process.rs:69`); forçamento em `E/S` (`app/process.rs:282`) e em `Observação e força` (`app/monitor.rs:607`) | Controles da planta apenas no painel **Planta** (`Ctrl+1`); forçamento concentrado em **Observação e força** (`Ctrl+5`); painel **E/S de campo** mantém a lista detalhada por sinal (LED, endereço, `F`, imagem vs. campo, falha, clique e hover xref) mais `Outras entradas` |
| **Ações de edição Ladder** | Barra `Programa` (`+ Ramo`, `Desfazer`, `Refazer`), menu embutido `Editar` (`app/edit.rs:395-461`), menu de contexto na grade (`grid.rs:505-522, 1548-1557`), `Ctrl+K` (`app/palette.rs:122-183`) | Menu superior **Editar** (catálogo completo) + barra de ferramentas (`Desfazer`/`Refazer`) + menu de contexto na grade |
| **Comentário da rede** | Menu `Editar → Editar comentário` (`app/edit.rs:441`), contexto da rede (`grid.rs:1549`), duplo clique no título da rede (`grid.rs:1525`), painel `Propriedades` (`app/inspector.rs:1540-1563`), `F2` (`app/toolbar.rs:1052`) | Menu `Editar → Rede → Editar comentário` (`F2`) + painel **Propriedades** (`Ctrl+4`) + duplo clique/contexto na rede |
| **Validar e compilar** | Aba `Símbolos` (`app/edit.rs:524`), aviso de tags alteradas em `Observação e força` (`app/monitor.rs:434`) | Menu `Projeto → Validar e compilar` (mantendo o botão contextual quando o painel exigir recompilação) |
| **Liberar todas as forças** | Estado normal em `Observação e força` (`app/monitor.rs:479`) e estado desatualizado no mesmo painel (`app/monitor.rs:431`) | Menu `Depurar → Liberar todas as forças` + ação no painel **Observação e força** (`Ctrl+5`) |

### 1.2 Lacunas e inconsistências encontradas na auditoria

1. **Menus misturados:** `Arquivo` abriga `Paleta de comandos`, `Tutorial interativo` e `Atalhos e instruções` (`app/toolbar.rs:754-765`); `Simulação` mistura modos do CLP, aprendizado (`Trilha`, `Desafios`, `Caça-falhas`, `Modo exercício`), visualização (`Mostrar planta`, `Ampliar a planta`, `Tema`) e depuração (`Scan em câmera lenta`, `Avançar fase`).
2. **Recursos fora dos menus e de `Ctrl+K`:**
   - **Diagnósticos** só abre pela barra de status (`app/toolbar.rs:853-868`), não aparece em nenhum menu nem em `Ctrl+K`, e **`Esc` não fecha a janela** (`app/toolbar.rs:912-924`).
   - **Ampliar a planta** (`app/toolbar.rs:196-203`, `app/process.rs:39-47`) não aparece em `Ctrl+K`.
   - **Desafios** (`app/toolbar.rs:174`) não aparece em `Ctrl+K`.
   - **Scan em câmera lenta** (`slow_scan`) e **Avançar fase** (`Shift+F10`) não aparecem em `Ctrl+K`.
   - **Painel de Referência cruzada** (previsto no `U1`) ainda não existe como painel próprio — hoje só funciona via tooltip, clique na planta/monitor (`app.rs:1166`) e destaque cruzado de redes (`grid.rs:1460-1474`).
3. **Inconsistência de persistência do tema:** `Ctrl+K → Alternar tema` (`app/palette.rs:624-632`) não salva a preferência com `platform::save_theme`, diferente do cabeçalho (`app/toolbar.rs:328`) e do menu `Simulação` (`app/toolbar.rs:218`).
4. **Lista de atalhos incompleta:** a janela `Atalhos da bancada` (`app/edit.rs:876-891`) omite `F1`, `Shift+F10`, `Ctrl+Shift+Z`, `Ctrl+Shift+S`, setas de navegação, `Tab` (autocompletar) e os comandos da planta ampliada (`Ctrl + roda`, duplo clique, `Esc` saindo da tela cheia).
5. **Status bar sem aviso de forçamentos:** `app/toolbar.rs:807-904` não exibe um indicador global de `Forçamentos ativos (N)` (previsto no `U2`).
6. **Painéis fixos sem recolher:** o painel inferior (`monitor`, `app.rs:1126`) não pode ser ocultado, minimizado nem reordenado; o painel direito (`plant`, `app.rs:1136`) só liga/desliga por inteiro e desaparece abaixo de `720 px`.

---

## 2. Inventário completo da interface atual (`f205dad`)

### 2.1 Cabeçalho (barra superior fixa)

| Controle | Onde aparece (`arquivo:linha`) | O que faz | Duplicado? | Lugar único proposto (U1/U2) | Só Educativo? |
| --- | --- | --- | --- | --- | --- |
| Logo `clpsim` | `app/toolbar.rs:77-103` | Identidade visual da aplicação (não clicável) | Não | Barra superior (identidade compacta) | Não |
| Menu `Arquivo` | `app/toolbar.rs:104` | Abre ações de projeto, importação/exportação e ajuda | Não | Menu **Arquivo** (sem itens de ajuda) | Não |
| ComboBox de aulas / título do projeto (`lesson`) | `app/toolbar.rs:105-143` | Mostra o nome do projeto/aula (com `*` se sujo) e abre qualquer uma das 17 aulas com estrelas | Sim (`Trilha de aulas` em `app/trail.rs:593` e `Ctrl+K` em `app/palette.rs:326`) | Nome do projeto na barra (sem dropdown); lista das 17 aulas vai para **Menu Aprender → Aulas** | Sim (lista de aulas); Não (título do projeto) |
| Menu `Simulação` | `app/toolbar.rs:144-222` | Agrupa execução, partidas, aulas/desafios, câmera lenta, planta e tema | Não | Dividido em **Simulação**, **Depurar**, **Exibir** e **Aprender** | Não |
| Relógio virtual (`MM:SS.cc`) | `app/toolbar.rs:223-236` | Exibe o tempo virtual decorrido da simulação | Não | Barra de ferramentas (grupo Simulação) ou barra de status | Não |
| Botão `Executar` | `app/toolbar.rs:248-254` | Compila alterações pendentes e coloca o CLP em `RUN` | Sim (`Simulação`, `Ctrl+K`, `F5`, `Espaço`) | Chave de modo `RUN/STOP/PROG` na barra (grupo Simulação) + menu `Simulação` | Não |
| Botão `Pausa` | `app/toolbar.rs:255-262` | Pausa a simulação mantendo o CLP em `RUN` pausado | Sim (`ComboBox rate`, `Ctrl+K`, `Espaço`) | Botão `Pausar/Retomar` na barra (grupo Simulação) + menu `Simulação` | Não |
| Botão `Passo` | `app/toolbar.rs:263-270` | Executa exatamente um ciclo de scan | Sim (`Ctrl+K`, `F10`) | Botão `Passo` na barra (grupo Depuração) + menu `Depurar` | Não |
| Botão `Parar` | `app/toolbar.rs:271-278` | Coloca o CLP em modo `STOP` | Sim (`Simulação`, `Ctrl+K`, `F6`) | Chave de modo `RUN/STOP/PROG` na barra (grupo Simulação) + menu `Simulação` | Não |
| ComboBox de velocidade (`rate`: `Pausa`, `0,1×`, `1×`, `10×`, `Máx.`) | `app/toolbar.rs:279-303` | Ajusta a velocidade do tempo virtual (inclui item redundante `Pausa`) | Sim (`Pausa` duplica `app/toolbar.rs:256`) | Seletor de velocidade na barra (grupo Simulação) + menu `Simulação`, **sem** o item `Pausa` | Não |
| Botão `Fases` / `Fases ✓` | `app/toolbar.rs:304-313` | Liga ou desliga o scan em câmera lenta por fases | Sim (`Simulação` em `app/toolbar.rs:185`) | Botão `Fases` na barra (grupo Depuração) + menu `Depurar` | Não |
| Botão `Claro` / `Escuro` | `app/toolbar.rs:314-331` | Alterna entre tema claro e escuro e salva preferência | Sim (`Simulação → Tema` em `app/toolbar.rs:205`, `Ctrl+K` em `app/palette.rs:284`) | Botão `Tema` no grupo Exibição da barra e menu **Exibir → Tema** | Não |
| Botão `Trilha` / `Trilha ★N` | `app/toolbar.rs:332-345` | Abre ou fecha a janela da trilha de 17 aulas | Sim (`Simulação` em `app/toolbar.rs:170`, aba `Exercício` em `app/trail.rs:276`, `Ctrl+K` em `app/palette.rs:109`) | Menu **Aprender → Trilha de aulas** (removido da barra) | Sim |
| Botão `?` | `app/toolbar.rs:346-350` | Abre a janela `Atalhos da bancada` | Sim (`Arquivo` em `app/toolbar.rs:762`, `Ctrl+K` em `app/palette.rs:291`, `F1`) | Menu **Ajuda → Atalhos e instruções** (`F1`); no `U3`, `?` contextual abre cartas de instrução | Não |

### 2.2 Menu `Arquivo`

| Item | Onde aparece (`arquivo:linha`) | O que faz | Duplicado? | Lugar único proposto (U1/U2) | Só Educativo? |
| --- | --- | --- | --- | --- | --- |
| `Novo projeto…` (`Ctrl+N`) | `app/toolbar.rs:645-651` | Abre o assistente para criar projeto livre ou com planta | Sim (`Ctrl+K` em `app/palette.rs:298`, `Ctrl+N`) | Menu **Arquivo** + barra (grupo Arquivo) | Não |
| `Abrir projeto ou cenário…` / `Abrir projeto .ron…` (`Ctrl+O`) | `app/toolbar.rs:652-655`, `platform/native.rs:54`, `platform/web.rs:6` | Abre seletor de arquivo `.ron` ou cenário `.toml` | Sim (`Ctrl+K` em `app/palette.rs:305`, `Ctrl+O`) | Menu **Arquivo** + barra (grupo Arquivo) | Não |
| Submenu `Recentes` (+ `Limpar recentes`) | `app/toolbar.rs:656-686` | Reabre um dos últimos 8 projetos nativos ou limpa a lista | Não | Menu **Arquivo → Recentes** | Não |
| `Salvar projeto` / `Baixar projeto .ron` (`Ctrl+S`) | `app/toolbar.rs:687-695` | Salva o projeto `.ron` atual (ou baixa na web) | Sim (`Ctrl+K` em `app/palette.rs:312`, `Ctrl+S`) | Menu **Arquivo** + barra (grupo Arquivo) | Não |
| `Salvar como…` (`Ctrl+Shift+S`) | `app/toolbar.rs:696-699` | Salva o projeto nativo escolhendo novo caminho | Sim (`Ctrl+K` em `app/palette.rs:319`, `Ctrl+Shift+S`) | Menu **Arquivo → Salvar como…** | Não |
| `Importar programa .ld…` | `app/toolbar.rs:701-704` | Importa arquivo texto `.ld` para o projeto aberto | Não | Menu **Arquivo → Importar → Programa .ld…** | Não |
| `Exportar programa .ld…` | `app/toolbar.rs:705-711` | Exporta o programa Ladder formatado no perfil ativo | Não | Menu **Arquivo → Exportar → Programa .ld…** | Não |
| `Exportar PLCopen XML…` | `app/toolbar.rs:712-723` | Exporta o programa no formato padrão PLCopen XML | Não | Menu **Arquivo → Exportar → PLCopen XML…** | Não |
| `Carregar perfil TOML…` | `app/toolbar.rs:724-727` | Carrega um perfil de CLP customizado (`.toml`) e converte o projeto | Não | Menu **Projeto → Perfil do CLP → Carregar perfil TOML…** | Não |
| `Exportar trace CSV…` | `app/toolbar.rs:728-739` | Simula e exporta histórico de sinais em CSV | Não | Menu **Arquivo → Exportar → Trace CSV…** | Não |
| `Compartilhar experimento (GIF, até 6 s)…` | `app/toolbar.rs:740-752` | Grava um GIF animado da bancada em execução (só nativo) | Não | Menu **Arquivo → Exportar → GIF do experimento…** | Não |
| `Paleta de comandos` (`Ctrl+K`) | `app/toolbar.rs:754-757` | Abre a busca rápida de comandos | Sim (`Ctrl+K` em `app/toolbar.rs:926`) | Menu **Ajuda → Paleta de comandos** (`Ctrl+K`) | Não |
| `Tutorial interativo` | `app/toolbar.rs:758-761` | Inicia o tour guiado de 3 passos (Executar, Forçar, Verificar) | Sim (botão em `Atalhos da bancada` em `app/edit.rs:901`) | Menu **Aprender → Tutorial interativo** (lugar único na barra de menus; botão contextual opcional dentro da janela de Ajuda apenas no Educativo) | Sim |
| `Atalhos e instruções` | `app/toolbar.rs:762-765` | Abre a janela `Atalhos da bancada` | Sim (`?` no cabeçalho em `app/toolbar.rs:347`, `Ctrl+K` em `app/palette.rs:291`, `F1`) | Menu **Ajuda → Atalhos e instruções** (`F1`) | Não |

### 2.3 Menu `Simulação`

| Item | Onde aparece (`arquivo:linha`) | O que faz | Duplicado? | Lugar único proposto (U1/U2) | Só Educativo? |
| --- | --- | --- | --- | --- | --- |
| `RUN · Executar` | `app/toolbar.rs:146` | Compila e inicia execução contínua | Sim (cabeçalho, `Ctrl+K`, `F5`) | Menu **Simulação → RUN** + chave de modo na barra | Não |
| `STOP · Parar` | `app/toolbar.rs:147` | Para o CLP mantendo o programa compilado | Sim (cabeçalho, `Ctrl+K`, `F6`) | Menu **Simulação → STOP** + chave de modo na barra | Não |
| `PROGRAM · Editar` | `app/toolbar.rs:148` | Coloca o CLP em modo de edição (`PROGRAM`) | Não (implícito ao editar) | Menu **Simulação → PROGRAM** + chave de modo na barra | Não |
| `Partida a quente` | `app/toolbar.rs:156` | Reinicia o CLP preservando memórias `retain` | Sim (`Ctrl+K` em `app/palette.rs:81`) | Menu **Simulação → Partida a quente** | Não |
| `Partida a frio` | `app/toolbar.rs:156` | Reinicia o CLP zerando memória e reaplicando valores iniciais | Sim (`Ctrl+K` em `app/palette.rs:88`) | Menu **Simulação → Partida a frio** | Não |
| `Reproduzir cenário` | `app/toolbar.rs:162-165` | Reexecuta a sequência de eventos programados da aula | Sim (barra do Monitor em `app/monitor.rs:84`, `Ctrl+K` em `app/palette.rs:74`) | Menu **Simulação → Reproduzir cenário** (oculto em projetos livres) | Sim |
| `Modo exercício` | `app/toolbar.rs:166-169` | Alterna entre programa em branco e gabarito da aula | Sim (aba `Exercício` em `app/trail.rs:301`, `Ctrl+K` em `app/palette.rs:95`) | Menu **Aprender → Modo exercício** + painel **Exercício** | Sim |
| `Trilha de aulas` | `app/toolbar.rs:170-173` | Abre a janela com as 17 aulas e estrelas | Sim (cabeçalho, aba `Exercício`, `Ctrl+K`) | Menu **Aprender → Trilha de aulas** | Sim |
| `Desafios` | `app/toolbar.rs:174-177` | Abre a janela com os 8 desafios avaliados | Não (falta em `Ctrl+K`) | Menu **Aprender → Desafios** (+ incluir em `Ctrl+K`) | Sim |
| `Caça-falhas` | `app/toolbar.rs:178-182` | Abre a aba `Exercício → Caça-falhas` | Sim (subaba em `app/trail.rs:272`, botão na Trilha em `app/trail.rs:636`, `Ctrl+K` em `app/palette.rs:116`) | Menu **Aprender → Caça-falhas** + subaba no painel **Exercício** | Sim |
| Checkbox `Scan em câmera lenta` | `app/toolbar.rs:184-188` | Ativa/desativa a execução fase a fase do scan | Sim (botão `Fases` no cabeçalho em `app/toolbar.rs:305`) | Menu **Depurar → Scan em câmera lenta** + botão `Fases` na barra (grupo Depuração) | Não |
| `Avançar fase` (`Shift+F10`) | `app/toolbar.rs:189-194` | Executa a próxima etapa interna do scan | Sim (`Próx. fase` na faixa de scan em `app/toolbar.rs:403`, `Shift+F10`) | Menu **Depurar → Avançar fase** + faixa contextual de scan | Não |
| Checkbox `Mostrar planta` | `app/toolbar.rs:195` | Mostra ou oculta o painel lateral direito inteiro | Sim (`Ocultar planta` em `app/edit.rs:33`, `Ctrl+K` em `app/palette.rs:207`) | Menu **Exibir → Painéis → Planta** (`Ctrl+1`) | Não |
| `Ampliar a planta` | `app/toolbar.rs:196-203` | Abre ou fecha a janela flutuante `Planta ampliada` com zoom e rótulos | Sim (botão `Ampliar` na aba `Planta` em `app/process.rs:39-47`; falta em `Ctrl+K`) | Menu **Exibir → Planta ampliada** + botão `Ampliar` no painel **Planta** (`Ctrl+1`) | Não |
| Seletor `Tema` (`Claro`, `Escuro`, `Seguir sistema`) | `app/toolbar.rs:205-221` | Escolhe o tema da interface e persiste a preferência | Sim (botão no cabeçalho em `app/toolbar.rs:321`, `Ctrl+K` em `app/palette.rs:284`) | Menu **Exibir → Tema** | Não |

### 2.4 Faixas contextuais no topo (abaixo do cabeçalho)

| Faixa / controle | Onde aparece (`arquivo:linha`) | O que faz | Duplicado? | Lugar único proposto (U1/U2) | Só Educativo? |
| --- | --- | --- | --- | --- | --- |
| Banner `Sessão anterior encontrada`: `Recuperar sessão`, `Descartar` | `app.rs:1092-1100`, `app/toolbar.rs:600-642` | Permite restaurar ou descartar rascunho de salvamento automático após fechamento inesperado | Não | Faixa contextual no topo (mantida; só aparece quando há rascunho pendente) | Não |
| Faixa `Ciclo de scan`: indicador 3 etapas (`1. Ler entradas → 2. Executar rede → 3. Escrever saídas`), `Próx. fase`, `Auto fases`/`Pausar fases`, selo `Imagem ≠ Campo (N)`, `Sair` | `app.rs:1101-1109`, `app/toolbar.rs:354-460` | Controla avanço manual/automático por fase do scan e evidencia divergências entre imagem e campo | Sim (`Próx. fase` duplica `Simulação → Avançar fase` em `app/toolbar.rs:189`) | Faixa contextual de depuração (só aparece quando `Fases` está ativo) + comandos em **Depurar** | Não |
| Faixa `Voltar no tempo`: `◀`, slider de histórico, `▶`, `Voltar ao presente` | `app.rs:1110-1118`, `app/toolbar.rs:462-526` | Navega pelos últimos 600 snapshots do CLP e sai da inspeção para a visão ao vivo | Não (`Esc` também sai em `app/toolbar.rs:922`) | Faixa contextual de inspeção temporal (só aparece ao clicar em `Tendências`/`Diagrama de bits`) + `Depurar → Voltar ao presente` | Não |

### 2.5 Área central — Programa (abas, paleta rápida, grade Ladder, Texto e Símbolos)

| Controle / aba | Onde aparece (`arquivo:linha`) | O que faz | Duplicado? | Lugar único proposto (U1/U2) | Só Educativo? |
| --- | --- | --- | --- | --- | --- |
| Aba `Ladder` | `app/edit.rs:18` | Exibe o editor visual de redes Ladder | Sim (`Ctrl+K` em `app/palette.rs:186`) | Aba do documento central + menu **Exibir → Editor Ladder** | Não |
| Aba `Texto` | `app/edit.rs:19` | Exibe o editor textual `.ld` (uma rede por linha) | Sim (`Ctrl+K` em `app/palette.rs:193`) | Aba do documento central + menu **Exibir → Editor Texto (.ld)** | Não |
| Aba `Símbolos` | `app/edit.rs:20` | Reúne seletor de perfil, `Validar e compilar`, CRUD simples de tags e fiação da planta | Sim (tags duplicam `Sidebar::Tags` em `app/inspector.rs:590`; perfil duplica `Ctrl+K` em `app/palette.rs:342`) | **Aposentar aba**: Perfil → **Menu Projeto**; Tags → painel **Tags** (`Ctrl+3`); Fiação → **Projeto → Fiação da planta** | Não |
| Botão `Ocultar planta` / `Mostrar planta` | `app/edit.rs:32-41` | Mostra ou oculta o painel lateral direito | Sim (`Simulação` em `app/toolbar.rs:195`, `Ctrl+K` em `app/palette.rs:207`) | **Removido** (substituído pelo fechar/minimizar dos painéis acopláveis e `Exibir → Painéis` / `Ctrl+1..9`) | Não |
| Botão `Mapa` | `app/edit.rs:43-49` | Mostra ou oculta o minimapa vertical das redes | Não | Menu **Exibir → Minimapa** + controle discreto no cabeçalho do editor Ladder | Não |
| Botão `Buscar` | `app/edit.rs:50-57` | Abre ou fecha a barra de busca de tag/endereço/instrução | Sim (`Ctrl+F` em `app/toolbar.rs:946`) | Menu **Editar → Buscar** (`Ctrl+F`) + barra contextual quando aberta | Não |
| Botões de zoom `−`, percentual, `+` | `app/edit.rs:58-68` | Reduz ou amplia a grade Ladder entre `60%` e `180%` | Não | Menu **Exibir → Zoom** + controle discreto no rodapé/canto do editor Ladder | Não |
| Barra de busca (`Anterior`, `Próximo`, contador, `×`) | `app/edit.rs:259-348` | Percorre ocorrências de tag, endereço ou mnemônico na grade | Não (`Enter`/`Shift+Enter`/`Esc`) | Faixa contextual do editor Ladder (mantida) | Não |
| 7 ícones da paleta rápida (`NO`, `NC`, `P`, `N`, `COIL`, `SET`, `RESET`) | `app/edit.rs:355-379`, `app/edit.rs:912-947` | Clique abre diálogo de inserção; arraste solta na grade ou cria ramo paralelo | Sim (`I`/`N`/`O` em `app/toolbar.rs:1058`, `Ctrl+K` em `app/palette.rs:122-141`) | Painel acoplável **Paleta de instruções** (`Ctrl+2`; no U5b segue estilo do fabricante) | Não |
| Botão `+ Bloco` (clicável e arrastável) | `app/edit.rs:381-387` | Insere ou arrasta qualquer bloco de função (padrão `TON`) | Sim (`T`, `Ctrl+K` TON/CTU) | Painel acoplável **Paleta de instruções** (`Ctrl+2`) | Não |
| Botão `+ Ramo` | `app/edit.rs:388-394` | Envolve a seleção num ramo paralelo ou expande a junção | Sim (menu `Editar` em `app/edit.rs:416`, contexto em `grid.rs:514`, `Propriedades` em `app/inspector.rs:1510`, `Ctrl+K` em `app/palette.rs:158`, tecla `B`) | Menu **Editar → Ramo → Novo ramo** (`B`) + painel **Paleta** / contexto | Não |
| Menu embutido `Editar` (15 itens: editar/remover/mover elemento, abrir Propriedades, gerenciar ramo, comentário e gerenciar rede) | `app/edit.rs:395-461` | Operações estruturais sobre elemento, ramo e rede selecionados | Sim (contexto em `grid.rs:505-522, 1548-1557`, atalhos em `app/toolbar.rs:1016-1057`, `Ctrl+K` em `app/palette.rs:158-168`) | **Promovido ao Menu superior Editar** (removido da sub-barra do editor) | Não |
| Botões `Desfazer` / `Refazer` | `app/edit.rs:463-470` | Desfaz ou refaz alterações estruturais do projeto | Sim (`Ctrl+Z`/`Ctrl+Y`/`Ctrl+Shift+Z`, `Ctrl+K` em `app/palette.rs:172-182`) | Barra de ferramentas superior (grupo Desfazer) + Menu **Editar** | Não |
| Botão `+ Nova rede` (rodapé da grade) | `grid.rs:1756-1762` | Adiciona uma rede vazia ao fim do diagrama | Sim (menu `Editar` em `app/edit.rs:445`, `Ctrl+K` em `app/palette.rs:165`, `Ctrl+Enter`) | Mantido no rodapé da grade (ação contextual natural) + Menu **Editar → Rede → Nova rede** | Não |
| Marcador de ponto de parada na rede | `grid.rs:1490-1505` | Alterna breakpoint na rede clicada | Sim (`F9` em `app/toolbar.rs:999`) | Mantido na margem da rede + barra (grupo Depuração) + Menu **Depurar** (`F9`) | Não |
| Cabeçalho da rede (arraste / duplo clique / menu de contexto: `Editar comentário`, `Remover rede`) | `grid.rs:1513-1557` | Reordena redes por arraste, abre edição de comentário ou remove a rede | Sim (menu `Editar` em `app/edit.rs:441-460`, `Propriedades` em `app/inspector.rs:1540`, `F2`, `Ctrl+Del`) | Mantido como manipulação direta/contexto da grade; comandos canônicos no Menu **Editar** | Não |
| Destaque cruzado na rede (`linked_hover`) | `grid.rs:1460-1474, 1482` | Tinge a rede e sua faixa lateral em azul quando o endereço em foco na planta ou tabela é usado nela | Não | Mantido na grade Ladder integrado ao hover do painel **Planta**, `Planta ampliada`, **E/S de campo** e **Referência cruzada** | Não |
| Menu de contexto do elemento (`Editar elemento`, `Inserir elemento`, `Criar ramo`, `Remover elemento`) | `grid.rs:505-522` | Edição rápida sobre a célula clicada com botão direito | Sim (menu `Editar` em `app/edit.rs:396-419`, atalhos `Enter`/`B`/`Del`) | Mantido como menu de contexto; comandos canônicos no Menu **Editar** | Não |
| Minimapa vertical clicável | `app/edit.rs:138-144`, `grid.rs:2542` | Seleciona e rola diretamente até a rede clicada | Não | Mantido no editor Ladder (ligado/desligado em **Exibir → Minimapa**) | Não |
| Aba `Texto`: `Aplicar texto`, `Reverter texto` | `app/edit.rs:215-224` | Valida/compila o código `.ld` editado ou descarta alterações voltando ao diagrama | Não | Mantidos na barra local do editor `Texto` (ação específica da aba) | Não |
| Aba `Símbolos`: ComboBox `Perfil`, `Validar e compilar` | `app/edit.rs:509-527` | Converte o projeto para um dos 5 perfis embutidos ou força recompilação | Sim (`Ctrl+K` em `app/palette.rs:338-348`; `Validar e compilar` também em `app/monitor.rs:434`) | Menu **Projeto → Perfil do CLP** e **Projeto → Validar e compilar** | Não |
| Aba `Símbolos`: `Abrir no painel lateral`, formulário `Nome`/`Endereço`/`Adicionar ou atualizar` e lista com `Remover` | `app/edit.rs:529-616` | CRUD simplificado de tags sem metadados nem UDT | Sim (subconjunto de `Sidebar::Tags` em `app/inspector.rs:590-1049`) | **Removido** (unificado no painel acoplável **Tags**, `Ctrl+3`) | Não |
| Aba `Símbolos`: grade `Fiação da planta` + `Aplicar fiação` | `app/edit.rs:618-636` | Edita o mapeamento porta da planta ↔ endereço do CLP e aplica as ligações no projeto | Não (no painel livre, fiação também está em `plant_view/free_editor.rs:94-110`) | Menu **Projeto → Fiação da planta…** (mantém o editor de fiação e o botão `Aplicar fiação` em diálogo modal dedicado, ou subaba de **Tags**/**Planta**) | Não |

### 2.6 Painel lateral direito (abas e controles internos)

| Aba / controle | Onde aparece (`arquivo:linha`) | O que faz | Duplicado? | Lugar único proposto (U1/U2) | Só Educativo? |
| --- | --- | --- | --- | --- | --- |
| Aba `Planta` (desenho via `plant_canvas`, selo `Sem energia`, controles da planta e `Sinais de campo`) | `app/process.rs:10, 29-66`, `app/plant_zoom.rs:116-164` | Desenho interativo da planta (toque, destaque cruzado planta ↔ Ladder e clique para ir à rede), controles da planta e lista resumida `Sinais de campo` | Sim (`Ctrl+K` em `app/palette.rs:214`) | Painel acoplável **Planta** (`Ctrl+1`) | Não |
| Botão `Ampliar` (cabeçalho da aba `Planta`) | `app/process.rs:39-47`, `app/plant_zoom.rs:75-81` | Abre ou fecha a janela flutuante `Planta ampliada` com zoom e rótulos | Sim (`Simulação → Ampliar a planta` em `app/toolbar.rs:196-203`) | Mantido no cabeçalho do painel **Planta** (`Ctrl+1`) + comando canônico em **Exibir → Planta ampliada** | Não |
| Editor `Dispositivos do painel` (em `Planta` quando painel livre): `Remover`, campos de fiação, tipo, nome, `NA`/`NF`, `Retenção`, `posições (2..=6)`, `Fins de curso`, `Adicionar` | `app/process.rs:56-61`, `plant_view/free_editor.rs:67-169` | Adiciona, configura, religa e remove dispositivos do painel de E/S livre | Não (fiação também editável em `app/edit.rs:618`) | Mantido dentro do painel acoplável **Planta** (somente em projetos com painel livre) | Não |
| Aba `E/S` (controles da planta + lista detalhada com `forçar` + `Outras entradas`) | `app/process.rs:11, 67-99, 192-286` | Mostra controles, detalhes por sinal (LED, endereço, `F` de forçado, imagem vs. campo, falha, clique para ir à rede e hover xref), botões de força por porta e `Outras entradas` não ligadas à planta | Sim (controles duplicam `Planta` em `app/process.rs:55`; força duplica `Observação e força` em `app/monitor.rs:607`; `Ctrl+K` em `app/palette.rs:221`) | Dividir sem perda: controles ficam em **Planta** (`Ctrl+1`), botões de força ficam em **Observação e força** (`Ctrl+5`), e o painel acoplável **E/S de campo** (`Exibir → Painéis`, ou subaba de `Planta`) mantém a lista detalhada por sinal (LED, endereço, `F`, imagem vs. campo, falha, clique à rede e hover xref) mais `Outras entradas` | Não |
| Aba `Falhas`: `Queda de energia`, ComboBox por porta, `Retirar todas as falhas` | `app/process.rs:12, 307-356` | Injeta ou remove falhas físicas nos sensores, atuadores e alimentação (oculta no caça-falhas) | Sim (`Ctrl+K` em `app/palette.rs:228`) | Painel acoplável **Injeção de falhas** (`Exibir → Painéis`) + ação `Simulação → Retirar todas as falhas` | Não |
| Aba `Tags`: `+ Nova tag`, filtro, tabela (`↗` ir à rede, `×` remover), tabela de membros UDT/array, editor `Tipos personalizados (UDT)`, formulário `Adicionar/Editar tag` (`Escolher tipo`, `Limpar`) | `app/process.rs:13`, `app/inspector.rs:590-1049`, `app/structured.rs:119-184` | Gerencia todas as tags, arrays, UDTs, valores iniciais, comentários e valores ao vivo | Sim (formulário duplicado em `Propriedades` em `app/inspector.rs:1533` e subconjunto em `Símbolos` em `app/edit.rs:530`; `Ctrl+K` em `app/palette.rs:235`) | Painel acoplável único **Tags** (`Ctrl+3`) | Não |
| Aba `Propriedades`: prévia ao vivo, `Instrução`, campos de operando/preset, `+ Criar tag`, `Aplicar elemento`, `+ Adicionar ramo`, `Inserir contato NA`, `Comentário da rede`, `Salvar metadados da tag` (`Abrir tabela`) | `app/process.rs:14`, `app/inspector.rs:1172-1635` | Inspeciona e edita o bloco/junção selecionado, comentário da rede e metadados da tag ligada | Sim (`ui.collapsing("Tags, arrays e tipos personalizados")` em `app/inspector.rs:1533` duplica o formulário inteiro de `Tags`; `Ctrl+K` em `app/palette.rs:242`) | Painel acoplável **Propriedades** (`Ctrl+4`), **removendo** a seção colapsável duplicada de criação completa de tags/UDTs | Não |

### 2.7 Painel inferior — Monitor (abas e controles internos)

| Aba / controle | Onde aparece (`arquivo:linha`) | O que faz | Duplicado? | Lugar único proposto (U1/U2) | Só Educativo? |
| --- | --- | --- | --- | --- | --- |
| Aba `Tendências` (`Selecionar sinais`, gráfico clicável/arrastável, legenda xref) | `app/monitor.rs:62, 123-269` | Plota curvas analógicas/digitais no tempo virtual e permite clicar/arrastar para viagem no tempo | Sim (`Ctrl+K` em `app/palette.rs:249`) | Painel acoplável **Tendências** (`Ctrl+6`) | Não |
| Aba `Diagrama de bits` (linhas digitais clicáveis) | `app/monitor.rs:63, 271-383` | Exibe ondas digitais (clique no nome salta à rede; clique/arraste na onda volta no tempo) | Sim (`Ctrl+K` em `app/palette.rs:256`) | Painel acoplável **Diagrama de bits** (`Ctrl+7`) | Não |
| Aba `Observação e força` (`Observar`, `Liberar todas as forças`, `Validar e compilar`, grupos `+`/`−`, botões `0`/`1`/`Forçar`/`Liberar`, checkbox `Gráfico`) | `app/monitor.rs:64, 425-670` | Monitora variáveis, arrays e UDTs, força entradas/saídas e marca sinais para o gráfico | Sim (botões de força repetidos em `Sidebar::Io` em `app/process.rs:282`; `Ctrl+K` em `app/palette.rs:263`) | Painel acoplável **Observação e força** (`Ctrl+5`) | Não |
| Aba `Eventos` | `app/monitor.rs:65, 101-118` | Mostra o log cronológico da simulação, compilações, falhas e forçamentos | Sim (`Ctrl+K` em `app/palette.rs:270`) | Painel acoplável **Eventos** (`Ctrl+9`) | Não |
| Aba `Exercício` — subaba `Verificar e dicas` (`Começar com programa em branco`/`Restaurar programa original`, `Verificar`, `Pedir dica`) | `app/monitor.rs:66`, `app/trail.rs:257-403` | Alterna modo prática da aula, executa verificações automáticas, concede estrelas e libera dicas | Sim (`Simulação → Modo exercício` em `app/toolbar.rs:166`, `Ctrl+K` em `app/palette.rs:95, 102, 277`) | Painel acoplável **Exercício** (`Exibir → Painéis` e menu **Aprender**) | Sim |
| Aba `Exercício` — subaba `Cenário` (`+ Adicionar evento`, `+ Adicionar verificação`, `Remover`, `Verificar`, `Reproduzir cenário`) | `app/scenario_editor.rs` | Edita nome, enunciado, duração, seed, eventos e asserções do cenário ativo sem TOML/RON e roda os dois comandos | Não | Subaba do painel acoplável **Exercício** | Não |
| Aba `Exercício` — subaba `Caça-falhas` (`Seed`, `Iniciar caça-falhas`/`Nova rodada`, ComboBoxes porta/falha, `Enviar diagnóstico`, `Revelar gabarito`) | `app/trail.rs:267-274, 405-543` | Inicia e avalia rodadas de diagnóstico de falha oculta por seed | Sim (`Simulação → Caça-falhas` em `app/toolbar.rs:178`, botão na Trilha em `app/trail.rs:636`, `Ctrl+K` em `app/palette.rs:116`) | Subaba do painel acoplável **Exercício** + menu **Aprender → Caça-falhas** | Sim |
| Botão `Trilha de aulas` (canto direito da sub-barra de `Exercício`) | `app/trail.rs:275-279` | Abre a janela da trilha de 17 aulas | Sim (cabeçalho, `Simulação`, `Ctrl+K`) | **Removido** (unificado em **Aprender → Trilha de aulas**) | Sim |
| Botão `Reproduzir cenário` / `Encerrar reprodução` (canto direito da barra do Monitor) | `app/monitor.rs:78-86` | Executa ou interrompe a demonstração automática dos eventos da aula | Sim (`Simulação → Reproduzir cenário` em `app/toolbar.rs:162`, `Ctrl+K` em `app/palette.rs:74`) | Menu **Simulação → Reproduzir cenário** (com botão contextual `Encerrar reprodução` apenas enquanto ativo) | Sim |

### 2.8 Barra de status inferior

| Indicador / controle | Onde aparece (`arquivo:linha`) | O que faz | Duplicado? | Lugar único proposto (U1/U2) | Só Educativo? |
| --- | --- | --- | --- | --- | --- |
| LED + estado (`RUN`, `STOP`, `PROGRAM`, `Pausa`, `Falha`, `Sem energia`, `Inspeção`) | `app/toolbar.rs:812-828` | Exibe o estado operacional atual do CLP | Não | Barra de status (LED de modo, à esquerda) | Não |
| Nome do perfil ativo | `app/toolbar.rs:830-834` | Mostra o perfil de CLP selecionado no projeto | Sim (aparece em `Símbolos` e `Novo projeto`) | Barra de status (clicável para abrir `Projeto → Perfil do CLP`) | Não |
| `Scan N / P ms` | `app/toolbar.rs:836-843` | Contador de scans executados e período virtual do ciclo | Não | Barra de status | Não |
| Botão `Erros N · Avisos N` | `app/toolbar.rs:845-868` | Mostra contagem em tempo real e abre/fecha `Diagnósticos` | Não (único ponto de acesso hoje!) | Barra de status (abre/foca o painel acoplável **Diagnósticos**, `Ctrl+8`) + Menu **Depurar** | Não |
| *(Novo no U2)* Aviso `Forçamentos ativos (N)` | *(Ausente em `f205dad`)* | Alerta quando há entradas/saídas forçadas e abre `Observação e força` | Não | Barra de status (clicável para focar **Observação e força**, `Ctrl+5`) | Não |
| Selo `Cenário` | `app/toolbar.rs:869-871` | Indica reprodução de cenário em andamento | Não | Barra de status (com botão contextual `Encerrar` quando ativo) | Sim |
| Selo `GIF done/total` | `app/toolbar.rs:873-875` | Mostra progresso da gravação de GIF (nativo) | Não | Barra de status (somente durante exportação) | Não |
| Selo `Rascunho salvo` | `app/toolbar.rs:876-878` | Indica que o autosave gravou o rascunho atual | Não | Barra de status | Não |
| Aviso de erro + botão `×` | `app/toolbar.rs:879-884` | Exibe o último aviso/erro e permite dispensá-lo | Não (registrado também em `Eventos`) | Barra de status (mantido) | Não |
| Aviso `Alterações pendentes. Execute para compilar.` | `app/toolbar.rs:885-890` | Avisa que o diagrama difere da última compilação | Não | Barra de status (mantido) | Não |
| `Custo X µs / limite Y µs` | `app/toolbar.rs:892-901` | Mostra tempo de execução do último scan frente ao watchdog | Não | Barra de status (à direita, sempre visível mesmo quando há aviso) | Não |

### 2.9 Janelas flutuantes, modais e sobreposições

| Janela / modal | Onde aparece (`arquivo:linha`) | O que faz | Duplicado? | Lugar único proposto (U1/U2) | Só Educativo? |
| --- | --- | --- | --- | --- | --- |
| Modal `Novo projeto` (`Nome`, `Perfil`, `Planta ou painel`, `Criar projeto`, `Cancelar`) | `app/new_project.rs:75-183` | Cria projeto livre ou com uma das 15 plantas | Não | Modal acionado por **Arquivo → Novo projeto…** (`Ctrl+N`) | Não |
| Janela `Inserir elemento` / `Editar elemento` (`Instrução`, operandos, `+ Criar tag`, sugestões, `Aplicar`, `Cancelar`) | `app/edit.rs:676-800` | Insere ou edita rapidamente um contato, bobina ou bloco | Parcial (edição também possível em `Propriedades` em `app/inspector.rs:1183`) | Mantida como diálogo modal rápido ao clicar/arrastar ou teclar `Enter`/`I`/`N`/`O`/`T` | Não |
| Janela `Comentário da rede` (`Aplicar`, `Cancelar`) | `app/edit.rs:801-824` | Edita o texto do comentário de uma rede | Sim (`Propriedades` em `app/inspector.rs:1540`) | Mantida para `F2` / duplo clique no cabeçalho da rede (edição contínua em **Propriedades**) | Não |
| Modal `Alterações não salvas` (`Voltar`, `Descartar`, `Salvar`/`Baixar .ron`) | `app/edit.rs:825-871` | Protege alterações pendentes ao abrir outro projeto ou fechar a janela | Não | Modal de confirmação (mantido) | Não |
| Janela `Atalhos da bancada` (+ botão `Iniciar tutorial interativo`) | `app/edit.rs:874-908` | Lista teclas de atalho e permite reiniciar o tutorial | Sim (`Iniciar tutorial` duplica `Arquivo → Tutorial interativo` em `app/toolbar.rs:758`) | Janela acionada por **Ajuda → Atalhos e instruções** (`F1`); atualizar tabela completa e remover botão duplicado no modo Industrial | Não (botão de tutorial: Sim) |
| Janela `Diagnósticos` | `app/diagnostics.rs:182-307` | Lista erros e avisos com severidade e salta à rede/linha ao clicar | Não | **Promovida a painel acoplável Diagnósticos** (`Ctrl+8`, `Exibir → Painéis` e clique na barra de status) | Não |
| Janela `Trilha de aulas` (`Abrir`, `Praticar`, `Iniciar Caça-falhas (motor)`) | `app/trail.rs:545-674` | Mostra progresso das 17 aulas em estrelas e lança aula, prática ou caça-falhas | Sim (`Abrir` duplica ComboBox `lesson` em `app/toolbar.rs:127`; `Caça-falhas` duplica `Simulação`) | Janela acionada por **Aprender → Trilha de aulas** | Sim |
| Janela `Desafios` (`Abrir desafio`, `Avaliar`, `Pedir dica`, `Recomeçar`) | `app/challenge.rs:193-425` | Lista os 8 desafios, requisitos, dicas progressivas e estrelas | Não | Janela ou painel acionado por **Aprender → Desafios** | Sim |
| Janela flutuante e sobreposição de tela cheia `Planta ampliada`: selo `Sem energia`, zoom `−`/`+`/percentual, `Ajustar`, modos de rótulo (`Sem rótulos`, `TAG · endereço`, `Com nomes`) + legenda de cores, `Tela cheia`/`Voltar à janela`, `Fechar` (em tela cheia), seção recolhível `Comandos da planta` (oculta no painel livre), arrastar/duplo clique e destaque cruzado planta ↔ Ladder (clique salta à rede e sai da tela cheia) | `app.rs:1156`, `app/plant_zoom.rs:116-164, 167-370`, `plant_view/labels.rs:1-288`, `plant_view/equipment.rs:1-283` | Exibe a planta em tamanho grande ou tela cheia com zoom (`50%`–`800%`), pan, rótulos `TAG · endereço` nas 15 plantas e destaque cruzado com o Ladder | Sim (abertura duplicada entre `Ampliar` em `app/process.rs:39-47` e `Simulação → Ampliar a planta` em `app/toolbar.rs:196-203`) | Abertura canônica pelo botão `Ampliar` do painel **Planta** (`Ctrl+1`) e por **Exibir → Planta ampliada** (removendo de `Simulação`), mantendo todos os controles internos da janela flutuante e da tela cheia | Não |
| Sobreposição `Tutorial interativo` (`Pular tutorial`, `Anterior`, `Próximo`/`Concluir`) | `app/tutorial.rs:134-292` | Balões guiados em 3 passos ancorados nos botões reais | Não | Motor reaproveitado no `U7` (mini-aulas), acionado por **Aprender → Tutorial interativo** | Sim |
| Modal `Paleta de comandos` (`Ctrl+K`) | `app/palette.rs:414-542` | Busca incremental e execução por teclado de comandos da bancada | Não | Modal global acionado por `Ctrl+K` e **Ajuda → Paleta de comandos** | Não |

### 2.10 Paleta de comandos `Ctrl+K` (todos os itens)

Todos os itens definidos em `app/palette.rs:42-351` (62 entradas no total em aulas: 40 comandos fixos + 17 aulas + 5 perfis; em projetos livres, `Reproduzir cenário`, `Alternar modo exercício` e `Verificar solução` são filtrados em `app/palette.rs:420-429`):

| Categoria / item `Ctrl+K` | Onde aparece (`arquivo:linha`) | O que faz | Duplicado? | Comando canônico (U1/U2) | Só Educativo? |
| --- | --- | --- | --- | --- | --- |
| `Simulação · Executar programa (RUN)` (`F5`) | `app/palette.rs:44-50` | Compila e coloca o CLP em `RUN` | Sim (cabeçalho, menu `Simulação`) | `Simulação → RUN` | Não |
| `Simulação · Pausar execução` (`Espaço`) | `app/palette.rs:51-57` | Pausa a simulação | Sim (cabeçalho, velocidade) | `Simulação → Pausar/Retomar` | Não |
| `Simulação · Avançar um scan (Passo)` (`F10`) | `app/palette.rs:58-64` | Executa um ciclo de scan | Sim (cabeçalho) | `Depurar → Passo (um scan)` | Não |
| `Simulação · Parar CLP (STOP)` (`F6`) | `app/palette.rs:65-71` | Coloca o CLP em `STOP` | Sim (cabeçalho, menu `Simulação`) | `Simulação → STOP` | Não |
| `Simulação · Reproduzir cenário da aula` | `app/palette.rs:72-78` | Reproduz eventos agendados da aula | Sim (`Simulação`, barra do Monitor) | `Simulação → Reproduzir cenário` | Sim |
| `Simulação · Partida a quente` | `app/palette.rs:79-85` | Reinicia preservando `retain` | Sim (`Simulação`) | `Simulação → Partida a quente` | Não |
| `Simulação · Partida a frio` | `app/palette.rs:86-92` | Reinicia zerando memória | Sim (`Simulação`) | `Simulação → Partida a frio` | Não |
| `Simulação · Alternar modo exercício` | `app/palette.rs:93-99` | Alterna programa em branco / gabarito | Sim (`Simulação`, aba `Exercício`) | `Aprender → Modo exercício` | Sim |
| `Simulação · Verificar solução do exercício` | `app/palette.rs:100-106` | Roda asserções da aula aberta | Sim (aba `Exercício`) | `Aprender → Verificar solução` | Sim |
| `Aulas · Abrir trilha de aulas e estrelas` | `app/palette.rs:107-113` | Abre a janela da trilha | Sim (cabeçalho, `Simulação`, `Exercício`) | `Aprender → Trilha de aulas` | Sim |
| `Aulas · Abrir modo caça-falhas` | `app/palette.rs:114-120` | Abre a subaba Caça-falhas | Sim (`Simulação`, `Exercício`, `Trilha`) | `Aprender → Caça-falhas` | Sim |
| `Edição · Inserir contato NA` (`I`) | `app/palette.rs:121-127` | Abre diálogo para contato `NO` (mostra mnemônico do perfil) | Sim (paleta Ladder, `I`) | `Editar → Elemento` / painel **Paleta** | Não |
| `Edição · Inserir contato NF` (`N`) | `app/palette.rs:128-134` | Abre diálogo para contato `NC` | Sim (paleta Ladder, `N`) | `Editar → Elemento` / painel **Paleta** | Não |
| `Edição · Inserir bobina` (`O`) | `app/palette.rs:135-141` | Abre diálogo para `COIL` | Sim (paleta Ladder, `O`) | `Editar → Elemento` / painel **Paleta** | Não |
| `Edição · Inserir temporizador TON` (`T`) | `app/palette.rs:142-148` | Abre diálogo para `TON` | Sim (`+ Bloco`, `T`) | `Editar → Elemento` / painel **Paleta** | Não |
| `Edição · Inserir contador CTU` | `app/palette.rs:149-155` | Abre diálogo para `CTU` | Sim (`+ Bloco`) | `Editar → Elemento` / painel **Paleta** | Não |
| `Edição · Criar ramo paralelo (selo)` (`B`) | `app/palette.rs:156-162` | Cria ramo paralelo na seleção | Sim (`+ Ramo`, menu `Editar`, contexto, `B`) | `Editar → Ramo → Novo ramo` | Não |
| `Edição · Adicionar nova rede` (`Ctrl+Enter`) | `app/palette.rs:163-169` | Adiciona nova rede ao programa | Sim (`+ Nova rede`, menu `Editar`, `Ctrl+Enter`) | `Editar → Rede → Nova rede` | Não |
| `Edição · Desfazer última alteração` (`Ctrl+Z`) | `app/palette.rs:170-176` | Desfaz última edição | Sim (`Desfazer`, `Ctrl+Z`) | `Editar → Desfazer` | Não |
| `Edição · Refazer alteração` (`Ctrl+Y`) | `app/palette.rs:177-183` | Refaz edição desfeita | Sim (`Refazer`, `Ctrl+Y`) | `Editar → Refazer` | Não |
| `Visão · Abrir aba Ladder` | `app/palette.rs:184-190` | Troca editor central para `Ladder` | Sim (aba `Ladder`) | `Exibir → Editor Ladder` | Não |
| `Visão · Abrir aba Texto (.ld)` | `app/palette.rs:191-197` | Troca editor central para `Texto` | Sim (aba `Texto`) | `Exibir → Editor Texto (.ld)` | Não |
| `Visão · Abrir aba Símbolos e fiação` | `app/palette.rs:198-204` | Troca editor central para `Símbolos` | Sim (aba `Símbolos`) | Substituir por `Projeto → Fiação da planta` (tags já têm item próprio) | Não |
| `Visão · Mostrar ou ocultar painel da planta` | `app/palette.rs:205-211` | Alterna visibilidade da lateral direita | Sim (`Simulação`, `Ocultar planta`) | `Exibir → Painéis → Planta` (`Ctrl+1`) | Não |
| `Visão · Painel lateral: Planta` | `app/palette.rs:212-218` | Foca o painel `Planta` | Sim (aba `Planta`) | `Exibir → Painéis → Planta` (`Ctrl+1`) | Não |
| `Visão · Painel lateral: Entradas e saídas (E/S)` | `app/palette.rs:219-225` | Foca a aba `E/S` | Sim (aba `E/S`) | `Exibir → Painéis → E/S de campo` | Não |
| `Visão · Painel lateral: Injeção de falhas` | `app/palette.rs:226-232` | Foca a aba `Falhas` | Sim (aba `Falhas`) | `Exibir → Painéis → Injeção de falhas` | Não |
| `Visão · Painel lateral: Tags` | `app/palette.rs:233-239` | Foca a aba `Tags` | Sim (aba `Tags`) | `Exibir → Painéis → Tags` (`Ctrl+3`) | Não |
| `Visão · Painel lateral: Propriedades do elemento` | `app/palette.rs:240-246` | Foca a aba `Propriedades` | Sim (aba `Propriedades`, menu `Editar`) | `Exibir → Painéis → Propriedades` (`Ctrl+4`) | Não |
| `Visão · Monitor: Tendências` | `app/palette.rs:247-253` | Foca a aba `Tendências` | Sim (aba `Tendências`) | `Exibir → Painéis → Tendências` (`Ctrl+6`) | Não |
| `Visão · Monitor: Diagrama de bits` | `app/palette.rs:254-260` | Foca a aba `Diagrama de bits` | Sim (aba `Diagrama de bits`) | `Exibir → Painéis → Diagrama de bits` (`Ctrl+7`) | Não |
| `Visão · Monitor: Observação e força` | `app/palette.rs:261-267` | Foca a aba `Observação e força` | Sim (aba `Observação e força`) | `Exibir → Painéis → Observação e força` (`Ctrl+5`) | Não |
| `Visão · Monitor: Eventos` | `app/palette.rs:268-274` | Foca a aba `Eventos` | Sim (aba `Eventos`) | `Exibir → Painéis → Eventos` (`Ctrl+9`) | Não |
| `Visão · Monitor: Exercício` | `app/palette.rs:275-281` | Foca a aba `Exercício` | Sim (aba `Exercício`) | `Exibir → Painéis → Exercício` | Sim |
| `Visão · Alternar tema claro / escuro` | `app/palette.rs:282-288` | Alterna tema (hoje sem salvar em disco) | Sim (cabeçalho, `Simulação → Tema`) | `Exibir → Tema` (corrigir persistência) | Não |
| `Visão · Mostrar atalhos da bancada` (`F1`) | `app/palette.rs:289-295` | Abre a janela de atalhos | Sim (`?`, `Arquivo`, `F1`) | `Ajuda → Atalhos e instruções` (`F1`) | Não |
| `Arquivo · Novo projeto…` (`Ctrl+N`) | `app/palette.rs:296-302` | Abre assistente de novo projeto | Sim (`Arquivo`, `Ctrl+N`) | `Arquivo → Novo projeto…` | Não |
| `Arquivo · Abrir projeto ou cenário…` (`Ctrl+O`) | `app/palette.rs:303-309` | Abre arquivo `.ron`/`.toml` | Sim (`Arquivo`, `Ctrl+O`) | `Arquivo → Abrir…` | Não |
| `Arquivo · Salvar projeto` (`Ctrl+S`) | `app/palette.rs:310-316` | Salva projeto atual | Sim (`Arquivo`, `Ctrl+S`) | `Arquivo → Salvar` | Não |
| `Arquivo · Salvar projeto como…` (`Ctrl+Shift+S`) | `app/palette.rs:317-323` | Salva projeto em novo arquivo | Sim (`Arquivo`, `Ctrl+Shift+S`) | `Arquivo → Salvar como…` | Não |
| `Aula · Abrir aula: <17 aulas>` | `app/palette.rs:326-336` | Abre qualquer uma das 17 aulas embutidas | Sim (ComboBox `lesson`, `Trilha`) | `Aprender → Aulas` | Sim |
| `Perfil · Converter perfil: <5 perfis>` | `app/palette.rs:338-348` | Converte o projeto para o perfil escolhido | Sim (ComboBox `Perfil` em `Símbolos`) | `Projeto → Perfil do CLP` | Não |

> **Itens faltantes a acrescentar em `Ctrl+K` no U1/U2:** `Ampliar a planta`, `Abrir Diagnósticos` (`Ctrl+8`), `Abrir Referência cruzada`, `Abrir Desafios` *(Só Educativo)*, `Scan em câmera lenta (Fases)`, `Avançar fase` (`Shift+F10`), `Restaurar layout` e `Alternar modo Educativo / Industrial` (`U5a`).

### 2.11 Atalhos de teclado (todos os atalhos)

| Atalho | Escopo atual | Onde aparece (`arquivo:linha`) | O que faz | Listado em `Atalhos`? | Destino / observação (U1/U2) | Só Educativo? |
| --- | --- | --- | --- | --- | --- | --- |
| `Esc` | Global (exceto wizard) | `app/toolbar.rs:912-924`, `app/plant_zoom.rs:49-53` | Sai da tela cheia da `Planta ampliada` voltando à janela flutuante, fecha janelas/modais, busca, paleta `Ctrl+K` e sai da viagem no tempo | Sim (tela cheia só em tooltip) | Manter global; documentar saída da tela cheia em `Atalhos` e **incluir fechamento de Diagnósticos** se flutuante | Não |
| `Ctrl+K` | Global (exceto wizard) | `app/toolbar.rs:925-937` | Abre ou fecha a Paleta de comandos | Sim | Menu `Ajuda → Paleta de comandos` | Não |
| `Ctrl+F` | Global (sem modal) | `app/toolbar.rs:945-962` | Vai para `Ladder` e abre a barra de busca | Sim | Menu `Editar → Buscar` | Não |
| `Ctrl+N` | Global (sem modal) | `app/toolbar.rs:963-971` | Abre o assistente `Novo projeto` | Sim | Menu `Arquivo → Novo projeto…` | Não |
| `Ctrl+S` | Global (sem modal) | `app/toolbar.rs:972-974` | Salva (ou baixa) o projeto | Sim | Menu `Arquivo → Salvar` | Não |
| `Ctrl+Shift+S` | Global (sem modal) | `app/toolbar.rs:972-974` | Salva projeto como… | Não | Menu `Arquivo → Salvar como…` (incluir na ajuda) | Não |
| `Ctrl+O` | Global (sem modal) | `app/toolbar.rs:975-977` | Abre projeto ou cenário | Sim | Menu `Arquivo → Abrir…` | Não |
| `F5` | Global (sem modal) | `app/toolbar.rs:978-980` | Compila e inicia `RUN` | Sim | Menu `Simulação → RUN` | Não |
| `F6` | Global (sem modal) | `app/toolbar.rs:981-983` | Coloca o CLP em `STOP` | Sim | Menu `Simulação → STOP` | Não |
| `F10` | Global (sem modal) | `app/toolbar.rs:984-992` | Avança um scan (`Passo`) | Sim | Menu `Depurar → Passo` | Não |
| `Shift+F10` | Global (sem modal) | `app/toolbar.rs:984-989` | Ativa câmera lenta e avança uma fase do scan | Não | Menu `Depurar → Avançar fase` (incluir na ajuda) | Não |
| `F1` | Global (sem modal) | `app/toolbar.rs:993-995` | Abre `Atalhos da bancada` | Não | Menu `Ajuda → Atalhos e instruções` (incluir na ajuda) | Não |
| `F9` | Grade Ladder (sem foco em texto) | `app/toolbar.rs:999-1001` | Alterna ponto de parada na rede selecionada | Sim | Menu `Depurar → Ponto de parada` | Não |
| `Espaço` | Grade Ladder (sem foco em texto) | `app/toolbar.rs:1002-1008` | Pausa ou retoma a execução (`RUN`) | Sim | Menu `Simulação → Pausar/Retomar` | Não |
| `Ctrl+Z` | Grade Ladder (sem foco em texto) | `app/toolbar.rs:1010-1012` | Desfaz última alteração estrutural | Sim | Menu `Editar → Desfazer` | Não |
| `Ctrl+Shift+Z` / `Ctrl+Y` | Grade Ladder (sem foco em texto) | `app/toolbar.rs:1010-1015` | Refaz alteração desfeita | Parcial (`Ctrl+Y`) | Menu `Editar → Refazer` (listar ambos) | Não |
| `Ctrl+Enter` | Grade Ladder (sem foco em texto) | `app/toolbar.rs:1016-1018` | Adiciona nova rede | Sim | Menu `Editar → Rede → Nova rede` | Não |
| `Ctrl+Del` | Grade Ladder (sem foco em texto) | `app/toolbar.rs:1019-1021` | Remove a rede selecionada | Sim | Menu `Editar → Rede → Remover rede` | Não |
| `Setas` (`←`/`→`/`↑`/`↓`) | Grade Ladder (sem foco em texto) | `app/toolbar.rs:1024-1041` | Move o cursor de seleção na grade | Não | Navegação direta da grade (incluir na ajuda) | Não |
| `Alt+←` / `Alt+→` | Grade Ladder (sem foco em texto) | `app/toolbar.rs:1026-1029` | Move o elemento selecionado na rede | Sim | Menu `Editar → Elemento → Mover` | Não |
| `Alt+↑` / `Alt+↓` | Grade Ladder (sem foco em texto) | `app/toolbar.rs:1030-1036` | Move a rede para cima ou para baixo | Sim | Menu `Editar → Rede → Subir/Descer rede` | Não |
| `Alt+Shift+↑` / `Alt+Shift+↓` | Grade Ladder (sem foco em texto) | `app/toolbar.rs:1031-1033` | Reordena o ramo dentro da junção paralela | Sim | Menu `Editar → Ramo → Subir/Descer ramo` | Não |
| `Del` | Grade Ladder (sem foco em texto) | `app/toolbar.rs:1042-1048` | Remove o elemento selecionado | Sim | Menu `Editar → Elemento → Remover` | Não |
| `Shift+Del` | Grade Ladder (sem foco em texto) | `app/toolbar.rs:1043-1045` | Remove o ramo selecionado | Sim | Menu `Editar → Ramo → Remover ramo` | Não |
| `B` | Grade Ladder (sem foco em texto) | `app/toolbar.rs:1049-1051` | Cria ramo paralelo na seleção | Sim | Menu `Editar → Ramo → Novo ramo` | Não |
| `F2` | Grade Ladder (sem foco em texto) | `app/toolbar.rs:1052-1054` | Abre diálogo de comentário da rede | Sim | Menu `Editar → Rede → Editar comentário` | Não |
| `Enter` | Grade Ladder (sem foco em texto) | `app/toolbar.rs:1055-1057` | Edita o elemento selecionado (ou insere se vazio) | Sim | Menu `Editar → Elemento → Editar` | Não |
| `I` / `N` / `O` / `T` | Grade Ladder (sem foco em texto) | `app/toolbar.rs:1058-1067` | Insere `NO`, `NC`, `COIL` ou `TON` | Sim | Painel **Paleta** (no `U5b`, Mitsubishi usa `F5`–`F10` no modo Industrial) | Não |
| `Tab` | Campos de operando e watch | `app/edit.rs:729`, `app/inspector.rs:1318, 1402`, `app/monitor.rs:466` | Aceita a primeira sugestão de autocompletar | Não | Autocompletar de operandos (incluir na ajuda) | Não |
| `Enter` / `Shift+Enter` | Barra de busca (`Ctrl+F`) | `app/edit.rs:299-304` | Próxima / anterior ocorrência | Sim (tooltip) | Barra de busca | Não |
| `↑` / `↓` / `Enter` | Modal `Ctrl+K` | `app/palette.rs:464-472` | Navega e executa o comando selecionado | Sim (rodapé) | Paleta `Ctrl+K` | Não |
| `Enter` | Formulários (Novo projeto, Bloco, Comentário, Tags, Propriedades, Watch) | `app/new_project.rs:89`, `app/edit.rs:733, 808`, `app/inspector.rs:519-1607`, `app/monitor.rs:471` | Confirma/aplica o formulário ativo | Não | Padrão de formulários | Não |
| `Ctrl + roda` / arrastar / duplo clique | `Planta ampliada` (janela flutuante ou tela cheia) | `app/plant_zoom.rs:329-352` | Aplica zoom ancorado no cursor (`50%`–`800%`), desloca o desenho (pan) e ajusta a vista (`Ajustar`) | Não (tooltips na janela) | Mantidos na janela/tela cheia `Planta ampliada` (incluir na ajuda) | Não |
| *(Novo no U1)* `Ctrl+1..9` | Global | *(Previsto no `U1`)* | Mostra ou esconde cada painel acoplável principal | — | Menu `Exibir → Painéis` (ver tabela 3.4) | `Ctrl+1..9` não (`Exercício` sem slot obrigatório no Industrial) |

---

## 3. Proposta de arquitetura única (U1 e U2)

### 3.1 Barra de menus (8 menus canônicos do U2)

| Menu | Itens propostos (ordem sugerida) | Só Educativo? |
| --- | --- | --- |
| **Arquivo** | `Novo projeto…` (`Ctrl+N`), `Abrir…` (`Ctrl+O`), `Recentes ▸` (+ `Limpar recentes`), —, `Salvar` (`Ctrl+S`), `Salvar como…` (`Ctrl+Shift+S`), —, `Importar programa .ld…`, `Exportar ▸` (`Programa .ld…`, `PLCopen XML…`, `Trace CSV…`, `GIF do experimento…` [nativo]) | Não |
| **Editar** | `Desfazer` (`Ctrl+Z`), `Refazer` (`Ctrl+Y`), —, `Buscar…` (`Ctrl+F`), —, `Elemento ▸` (`Inserir…`, `Editar` `Enter`, `Remover` `Del`, `Mover à esquerda` `Alt+←`, `Mover à direita` `Alt+→`), `Ramo ▸` (`Novo ramo paralelo` `B`, `Selecionar junção`, `Subir ramo` `Alt+Shift+↑`, `Descer ramo` `Alt+Shift+↓`, `Remover ramo` `Shift+Del`), `Rede ▸` (`Nova rede` `Ctrl+Enter`, `Editar comentário` `F2`, `Subir rede` `Alt+↑`, `Descer rede` `Alt+↓`, `Remover rede` `Ctrl+Del`) | Não |
| **Exibir** | `Editor Ladder`, `Editor Texto (.ld)`, —, `Minimapa`, `Zoom ▸` (`Ampliar`, `Reduzir`, `100%`), `Planta ampliada` (alterna janela flutuante/tela cheia), —, `Painéis ▸` (lista completa da seção 3.4 com `Ctrl+1..9`), `Restaurar layout padrão`, —, `Tema ▸` (`Claro`, `Escuro`, `Seguir sistema`), `Modo da interface ▸` (`Educativo`, `Industrial` — `U5a`) | Não |
| **Projeto** | `Perfil do CLP ▸` (5 perfis embutidos + `Carregar perfil TOML…`), —, `Validar e compilar`, `Fiação da planta…` *(abre o editor de fiação com `Aplicar fiação`, hoje em `Símbolos`, em diálogo modal dedicado ou subaba de **Tags**/**Planta**)*, `Gerenciar tags e UDTs` (foca **Tags**, `Ctrl+3`) | Não |
| **Simulação** | `Modo RUN` (`F5`), `Modo STOP` (`F6`), `Modo PROGRAM`, —, `Pausar / Retomar` (`Espaço`), `Velocidade ▸` (`0,1×`, `1×`, `10×`, `Máx.`), —, `Partida a quente`, `Partida a frio`, —, `Reproduzir cenário` *(Só Educativo)*, `Retirar todas as falhas` | Não (exceto `Reproduzir cenário`: **Sim**) |
| **Depurar** | `Avançar um scan (Passo)` (`F10`), `Alternar ponto de parada` (`F9`), —, `Scan em câmera lenta (Fases)`, `Avançar fase` (`Shift+F10`), `Auto fases`, —, `Liberar todas as forças`, `Voltar ao presente` *(habilitado em inspeção)*, —, `Diagnósticos` (`Ctrl+8`), `Referência cruzada` | Não |
| **Aprender** | `Trilha de aulas`, `Aulas ▸` (lista das 17 aulas com estrelas), —, `Modo exercício (programa em branco)`, `Verificar solução`, —, `Desafios (8)`, `Caça-falhas`, —, `Biblioteca de cartas` *(U4b)*, `Tutorial interativo / Mini-aulas` *(U7 — lugar único na barra de menus)* | **Sim (menu inteiro)** |
| **Ajuda** | `Paleta de comandos…` (`Ctrl+K`), `Atalhos e instruções` (`F1`), `Sobre o clpsim / Documentação` *(sem repetir `Tutorial interativo` no menu; botão contextual dentro da janela de Ajuda é opcional só no Educativo)* | Não |

### 3.2 Barra de ferramentas agrupada (U2 — sem duplicados)

```text
[ Novo | Abrir | Salvar ] · [ Desfazer | Refazer ] · [ (RUN|STOP|PROG) | Pausar | 1× ▾ | 00:00.00 ] · [ Passo | Breakpoint | Fases ] · [ Tema | Planta ]
```

- **Grupo Arquivo:** `Novo`, `Abrir`, `Salvar` (com indicador `*` quando há alterações pendentes).
- **Grupo Desfazer:** `Desfazer`, `Refazer`.
- **Grupo Simulação:** chave seletora de modo de CLP real (`RUN` · `STOP` · `PROG`), botão único `Pausar`/`Retomar`, ComboBox de velocidade (`0,1×`, `1×`, `10×`, `Máx.` — sem `Pausa`) e relógio virtual `MM:SS.cc`.
- **Grupo Depuração:** `Passo` (`F10`), `Ponto de parada` (`F9`) e toggle `Fases` (câmera lenta).
- **Grupo Exibição:** `Tema` (claro, escuro ou seguir o sistema) e `Planta` (mostra ou oculta o painel da planta). Os dois ficam na barra porque são o que o aluno mais alterna durante a aula (a planta é a imagem do processo e o tema muda com a luz da sala); ambos continuam em `Exibir` e na paleta `Ctrl+K`. Decisão do PR de acabamento, que corrige a primeira versão deste inventário.
- **No modo Educativo (`U3`):** botões exibem ícone + rótulo curto e tooltip didático com atalho; no modo Industrial (`U5a`), ficam compactos (ícone + tooltip com atalho).
- **Fora da barra superior (removidos para eliminar poluição e repetição):** `Trilha` (→ `Aprender`), `?` (→ `Ajuda`), o botão `Trilha de aulas` repetido na aba `Exercício` (→ `Aprender → Trilha de aulas`) e dropdown gigante de 17 aulas (→ `Aprender → Aulas`).

### 3.3 Barra de status inferior (U2)

| Posição | Elemento | Interação |
| --- | --- | --- |
| Esquerda | **LED + estado** (`RUN`, `STOP`, `PROGRAM`, `Pausa`, `Falha`, `Sem energia`, `Inspeção`) | Somente leitura |
| Esquerda | **Perfil ativo** (ex.: `Siemens S7-1200`) | Clique abre `Projeto → Perfil do CLP` |
| Centro-esquerda | **`Scan N / P ms`** e **`Custo X µs / limite Y µs`** | Somente leitura (sempre visíveis) |
| Centro | **`Forçamentos ativos (N)`** *(novo no U2, destaque âmbar quando `N > 0`)* | Clique abre/foca **Observação e força** (`Ctrl+5`) |
| Centro | **`Erros N · Avisos N`** | Clique abre/foca **Diagnósticos** (`Ctrl+8`) |
| Centro-direita | Selos transitórios (`Cenário` + `Encerrar` *[Só Educativo]*, `GIF n/m`, `Rascunho salvo`, `Alterações pendentes`, aviso de erro com `×`) | Clique contextual |
| Direita | **Modo da interface** (`Educativo` / `Industrial` — `U5a`) | Clique alterna ou abre seletor |

### 3.4 Painéis acopláveis (U1) e atalhos `Ctrl+1..9`

Todo painel pode ser escondido, minimizado, arrastado, reordenado e dividido, com layout salvo e botão **`Exibir → Restaurar layout padrão`**.

| Atalho | Painel acoplável | Conteúdo / origem em `f205dad` | Visível por padrão? | Só Educativo? |
| --- | --- | --- | --- | --- |
| `Ctrl+1` | **Planta** | Desenho interativo com destaque cruzado planta ↔ Ladder, botão `Ampliar` (abre janela flutuante/tela cheia `Planta ampliada` com zoom, rótulos `TAG · endereço` e `Comandos da planta`), controles da planta, editor `Dispositivos do painel` (painel livre) e resumo de sinais (`app/process.rs:29-66`, `app/plant_zoom.rs:116-370`, `grid.rs:1460-1474`, `plant_view/free_editor.rs`) | Sim | Não |
| `Ctrl+2` | **Paleta de instruções** | Contatos, bobinas, `+ Bloco` e `+ Ramo` arrastáveis (`app/edit.rs:351-394`); no `U5b`, adapta-se por fabricante | Sim | Não |
| `Ctrl+3` | **Tags** | Tabela unificada de tags, arrays, UDTs, metadados e valores ao vivo (`app/inspector.rs:590-1049`, `app/structured.rs`); absorve `Símbolos` | Sim (aba lateral) | Não |
| `Ctrl+4` | **Propriedades** | Inspeção do elemento selecionado, comentário da rede e metadados da tag ligada (`app/inspector.rs:1172-1635`, sem duplicar o formulário completo de tags) | Sim (aba lateral) | Não |
| `Ctrl+5` | **Observação e força** | Watch, forçamento de E/S, grupos de arrays/UDTs e seleção para gráfico (`app/monitor.rs:425-670`) | Sim (aba inferior) | Não |
| `Ctrl+6` | **Tendências** | Gráfico de curvas no tempo virtual com viagem no tempo e seleção de sinais (`app/monitor.rs:123-269`) | Sim (aba inferior) | Não |
| `Ctrl+7` | **Diagrama de bits** | Ondas digitais com xref e viagem no tempo (`app/monitor.rs:271-383`) | Sim (aba inferior) | Não |
| `Ctrl+8` | **Diagnósticos** | Lista debounced de erros e avisos com salto à rede/linha (`app/diagnostics.rs:182-307`) | Oculto (abre pela status bar ou `Ctrl+8`) | Não |
| `Ctrl+9` | **Eventos** | Log cronológico da simulação (`app/monitor.rs:101-118`) | Sim (aba inferior) | Não |
| *(Menu `Exibir`)* | **Referência cruzada** | *(Novo no U1)* Lista estruturada de leituras/escritas por endereço/tag, complementando o tooltip atual (`app.rs:1166`) | Oculto | Não |
| *(Menu `Exibir` / `Aprender`)* | **Exercício** | Subabas `Verificar e dicas`, `Caça-falhas` e `Cenário` (`app/trail.rs:257-543`, `app/scenario_editor.rs`) | Sim no Educativo; a aba Cenário atende também projetos livres | **Sim** |
| *(Menu `Exibir`)* | **Injeção de falhas** | Queda de energia e falhas por porta (`app/process.rs:307-356`) | Oculto (aba opcional com Planta) | Não |
| *(Menu `Exibir`)* | **E/S de campo** | Lista detalhada de sinais físicos por porta (`app/process.rs:192-278`: LED, endereço, `F` de forçado, imagem vs. campo, falha, clique para ir à rede e hover xref) mais `Outras entradas` não ligadas à planta (`app/process.rs:67-99`), sem duplicar os botões da planta (**Planta**) nem os botões de força (**Observação e força**) | Oculto (ou subaba de `Planta`) | Não |

---

## 4. Checklist: o que fica visível só no modo Educativo

| Recurso | Local em `f205dad` | Destino em U1/U2 | Comportamento no modo Industrial |
| --- | --- | --- | --- |
| Menu **Aprender** inteiro | Espalhado em `Simulação` e `Arquivo` | Menu **Aprender** | Oculto |
| **Trilha de aulas** e lista das **17 aulas** (`lesson`, `Ctrl+K`) | `app/toolbar.rs:121-143, 170, 332`, `app/trail.rs:276, 545`, `app/palette.rs:109, 326` | `Aprender → Trilha de aulas` / `Aulas` | Oculto (aulas `.ron` ainda podem ser abertas via `Arquivo → Abrir…`) |
| **Modo exercício**, **Verificar** e **Pedir dica** | `app/toolbar.rs:166`, `app/trail.rs:288-403`, `app/palette.rs:95, 102` | Painel **Exercício** + `Aprender` | Oculto |
| **Reproduzir cenário** / selo `Cenário` | `app/toolbar.rs:162, 869`, `app/monitor.rs:79-86`, `app/palette.rs:74` | `Simulação → Reproduzir cenário` | Oculto |
| **Desafios** (8 desafios e estrelas) | `app/toolbar.rs:174`, `app/challenge.rs:193-425` | `Aprender → Desafios` | Oculto |
| **Caça-falhas** | `app/toolbar.rs:178`, `app/trail.rs:267, 405, 636`, `app/palette.rs:116` | `Aprender → Caça-falhas` / painel **Exercício** | Oculto |
| **Tutorial interativo** (e futuras mini-aulas `U7`) | `app/toolbar.rs:758`, `app/edit.rs:901`, `app/tutorial.rs:134-292` | `Aprender → Tutorial interativo` | Oculto (sem disparos automáticos no primeiro acesso) |
| **Cartas de instrução** (`U4b`) e **rótulos/dicas ricas** nos botões (`U3`) | *(Previstos na Onda 2)* | `Aprender → Biblioteca de cartas` e `?` contextual | Ocultos (barra enxuta por fabricante no `U5b`) |
