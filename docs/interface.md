# Bancada de programação

O desenho parte do esquema elétrico. Os barramentos e as posições de contato alinham as redes à esquerda. A planta fica à direita, com seus comandos ao alcance do mouse. O painel inferior compartilha a escala de tempo das medições.

```text
+ clpsim  Arquivo Editar Exibir Projeto Simulação Depurar Aprender Ajuda   Projeto +
| [Novo][Abrir][Salvar] | [Desf.][Refaz.] | PROG STOP [RUN] [Pausar] 1× 00:06 | ... |
| Programa   Ladder   Texto                     | Planta    E/S    Falhas  |
| contatos   bobinas   ramos    blocos          |                          |
| 01  |-----[ ]---------[/]---------( )---|     | desenho físico e leituras |
|     |--+--[ ]--+                        |     |                          |
| + Rede                                        |                          |
+ Tendências   Bits   Observação e força   Eventos   Exercício ------------+
| RUN  perfil  Scan 12   Force ativo (1)   Erros 0 · Avisos 0                     |
| Atual: 42 µs · Máx: 118 µs · Jitter: 3 µs · Ciclo: 10 ms · Estouros: 0         |
+---------------------------------------------------------------------------+
```

- No tema claro, aço `#16354B` identifica a barra de operação, papel `#FAFCFD` e traço `#B9CEDA` separam o desenho da grade, verde-petróleo `#007E6D` indica continuidade, âmbar `#A85800` identifica forçamento e vermelho `#BD3245` sinaliza falha ou parada. O botão **Tema** da barra alterna claro, escuro e alto contraste, e **Exibir → Tema** traz também **Seguir o sistema**; a paleta escura usa superfícies `#182029`, papel `#121921` e texto `#E4EDF5`. O alto contraste usa fundo preto, texto branco, contornos reforçados e cores vivas (verde, ciano, amarelo e vermelho) para leitura com baixa visão, e a escolha fica salva no diretório de configuração no desktop e no armazenamento local no site.
- A paleta de instruções é acoplável. Em layouts antigos, pressione **Ctrl+2** ou use **Exibir → Painéis** para abri-la. A paleta usa ícones vetoriais desenhados no mesmo alinhamento da grade: contatos NA/NF, bordas P/N e bobinas com marcas S/R. Os blocos TON, TOF, TP, RTO, TONR, CTU, CTD e CTUD mostram tempo ou contagem e uma barra de progresso ET/PT ou CV/PV enquanto o CLP está em RUN.
- Na planta, os comandos da barra lateral são pulsadores redondos (verde NA; a parada é vermelha mas NA, e só a emergência é NF) e o desenho aceita clique e arraste nas zonas de toque, nos sliders e na seletora; os controles mantidos continuam na aba E/S, que só mostra o valor do CLP e leva ao painel **Observação e força**, o único lugar onde se força e se libera um valor. Partículas, movimentos e falhas visuais (fio rompido, cadeado, sobrecarga e queda de energia) seguem o tempo virtual. As ondas da buzina não usam relógio do sistema.
- **Fluxo de energia no Ladder:** com o CLP em RUN, os fios que conduzem no scan atual ficam verdes com a corrente animada e param onde o contato abre; o trilho esquerdo da rede visitada acende, o direito acende quando a rede fecha o caminho e a faixa da rede energizada ganha um leve tom verde. Em STOP ou PROGRAM os trilhos voltam à cor neutra e os valores ao vivo somem.
- **Ampliar** (barra lateral, botão **Planta** da barra ou menu Exibir) abre a planta numa janela flutuante e **Tela cheia** ocupa a tela toda (Esc volta). Ctrl + roda do mouse dá zoom, arrastar o fundo move e duplo clique ajusta. Os rótulos `TAG · endereço` mostram, em cada sensor (azul) e atuador (laranja), como ele aparece no programa; passar o mouse num equipamento destaca as redes do Ladder que o usam, e passar o mouse num contato acende o equipamento.
- DejaVu Sans nos títulos ajuda a distinguir as áreas. Ubuntu nos controles e Hack nos endereços separam instruções de valores. O código e os estados também usam texto e formas.
- Os controles são nativos do egui. O painel inferior é redimensionável. A grade rola nas duas direções. A barra de ferramentas fica numa segunda linha, abaixo dos menus; abaixo de 1330 pontos de largura os botões mostram só o ícone. Em janelas estreitas (com menos de 880 pontos disponíveis na barra, como 800×600) ou quando há Force ativo, cenário em reprodução ou aviso na barra de estado, as métricas do scan e o aviso vão para uma segunda linha (com o botão **×** do aviso sempre reservado), e o cabeçalho do painel **Planta** mede também o aviso **Sem energia** para usar botões compactos ou empilhá-lo, sem sobrepor texto nem controles. Para liberar espaço no editor, feche ou minimize o painel **Planta** (**Exibir → Painéis** ou Ctrl+1).
- Todos os painéis laterais e inferiores são acopláveis: arraste a aba para reordenar ou soltar ao lado de outro painel, feche com o **x** da aba, minimize com o **–** (a aba vira uma etiqueta na faixa *Minimizados*) e traga de volta em **Exibir → Painéis**. Atalhos: Ctrl+1 Planta, Ctrl+2 Paleta de instruções, Ctrl+3 Tags, Ctrl+4 Propriedades, Ctrl+5 Observação e força, Ctrl+6 Tendências, Ctrl+7 Diagrama de bits, Ctrl+8 Diagnósticos, Ctrl+9 Eventos. A bancada guarda o layout entre sessões. **Restaurar layout padrão** repõe a organização original.
- Durante o arraste de uma aba, uma miniatura do painel acompanha o ponteiro e uma área destacada mostra exatamente onde ele vai cair: no centro de um grupo ele vira uma aba (e na faixa de abas a marca mostra a posição na ordem); nas bordas esquerda, direita, acima ou abaixo ele divide o grupo naquele lado. As zonas são amplas e têm histerese para não piscar na fronteira; **Esc** cancela e devolve tudo como estava. Ao soltar, o painel vai para o lugar destacado. As divisórias entre painéis têm uma área de arraste confortável e cada painel tem tamanho mínimo próprio, sem largura ou altura zero: quando o espaço fica estreito ou baixo, o conteúdo se adapta (o painel **Falhas**, por exemplo, organiza os controles em colunas quando fica largo e baixo) ou rola dentro do painel. As capturas abaixo mostram a prévia de **Falhas** acima do editor e o resultado depois de soltar, com todos os controles visíveis.
- **Ctrl+Z** desfaz a última mudança na bancada. Se você editou uma rede e depois moveu um painel, o primeiro Ctrl+Z devolve o painel ao lugar anterior e o segundo desfaz a edição da rede. Use **Ctrl+Y** ou **Ctrl+Shift+Z** para refazer. Os mesmos comandos ficam no menu **Editar**, na barra de ferramentas e na paleta **Ctrl+K**. Se a aba Texto tiver um rascunho inválido editado depois do último movimento de painel, **Desfazer** e **Refazer** ficam desabilitados e a dica do botão e do menu explica que é preciso corrigir ou reverter o texto; o passo de layout continua guardado no histórico.
- Cada arraste de aba ou divisória conta uma vez, mesmo que você mude de direção várias vezes. **Esc** cancela o arraste em andamento. Você também pode desfazer o fechamento, a minimização, a reabertura de um painel e a restauração do layout padrão. Apenas selecionar outra aba deixa o histórico intacto.
- A bancada guarda até 64 mudanças de layout no projeto aberto. Reorganizar os painéis mantém a simulação no estado atual e o programa intacto. Ao abrir outro projeto ou reiniciar o aplicativo, a bancada conserva a disposição dos painéis e começa um novo histórico.
- Para aprender sem susto, abra **Aprender → Tours guiados (30–60 s)** ou **Aprender → Mini-aulas (15 plantas)** (ou **Ctrl+K → Aprender**): tours curtos destacam a área real da tela a cada passo, e cada uma das 15 plantas tem uma mini-aula com a máquina, sensores e atuadores com tag e endereço, o objetivo do programa e um desafio de 1 passo. Esc fecha o balão; **Aprender → Mini-aula desta planta** (ou o botão **Mini-aula** na aba **Exercício**, nas aulas) abre direto a explicação da planta aberta.

![Painéis no arranjo padrão (claro)](images/paineis-padrao-claro.png)
![Painéis personalizados: Eventos ao lado dos monitores, Diagrama de bits minimizado (escuro)](images/paineis-personalizado-escuro.png)
![Prévia de arraste: painel Falhas acima do editor, com miniatura junto ao ponteiro (claro)](images/paineis-arraste-previa-claro.png)
![Painel Falhas solto acima do editor: controles em três colunas, sem corte (claro)](images/paineis-falhas-solto-editor.png)
![Prévia de arraste: painel Falhas acima do editor, com miniatura junto ao ponteiro (escuro)](images/paineis-arraste-previa-escuro.png)

## Barra superior e botões didáticos

A janela tem oito menus (Arquivo, Editar, Exibir, Projeto, Simulação, Depurar, Aprender, Ajuda) e uma barra de ferramentas em cinco grupos: Arquivo, Editar, Simulação (chave **PROG/STOP/RUN**, Pausar/Retomar, velocidade e relógio virtual), Depuração (Passo, Breakpoint, Fases) e Exibição (Tema, Planta). Todo comando da barra também está num menu e na paleta **Ctrl+K**. A chave de modo funciona como a de um CLP real: um LED acende na posição ativa e **F5** leva a RUN. Com o CLP em RUN, uma edição válida do programa entra entre scans (online edit) e mantém o relógio, os forçamentos e os valores retentivos; se o rascunho tiver erro, o CLP segue com o último programa válido, e trocar a fiação, a planta ou o perfil ainda pede parar e recompilar. O selo **Online** ou **Offline** da barra de status abre a janela **Online/offline e comparação**, que lista as diferenças entre o projeto do editor e o projeto carregado no CLP por seção (perfil, planta, hardware, fiação, painel, programa, texto estruturado, POUs, tags, metadados, UDTs, receitas, cenários, desafio e alarmes), com resumo da quantidade de alterações. No modo offline, as edições ficam só no projeto local e o CLP continua executando o último projeto carregado; o botão **Baixar para o CLP** (habilitado em STOP ou PROGRAM) recomeça a simulação com relógio e forçamentos zerados, e **Carregar do CLP** substitui o editor pelo projeto do CLP, marcando-o como alterado em relação ao arquivo salvo. Os comandos também ficam em **Projeto → Ficar online/offline** e **Projeto → Online/offline e comparação…** e na paleta **Ctrl+K**. Em **Projeto → Receitas de parâmetros…** (ou `Ctrl+K` → *Receitas de parâmetros…*) fica a janela **Receitas de parâmetros**: lista as receitas da planta ativa guardadas no `.clpsim`, edita nome, descrição e linhas `TAG = valor`, e oferece **Salvar receita**, **Remover** e **Aplicar receita**. Aplicar no modo online grava os valores nas tags do CLP e nos valores iniciais do projeto; no modo offline atualiza só o projeto local até o download. A janela se ajusta à largura disponível, limita a lista de receitas a uma rolagem própria e rola o formulário em telas baixas; erros de validação e o resultado da aplicação, com o diff `TAG: anterior → novo`, aparecem na própria janela, e sem cenário ativo ela explica que a planta precisa existir antes de salvar receitas.

Os comandos **Depurar → Entrar na rotina** (`F11`), **Pular chamada** (`Ctrl+F10`) e **Sair da rotina** (`Shift+F11`) também estão na paleta **Ctrl+K** com o atalho ao lado e ficam habilitados quando há um scan pausado por ponto de parada, fase ou passo anterior. **Entrar** avança uma rede e para antes da rotina chamada; **Pular** executa a chamada inteira e para na rede seguinte do chamador; **Sair** executa até o retorno da rotina e para no chamador visível (na Main, conclui o scan). Invólucros transparentes de POU não aparecem como parada, a rede atual fica selecionada e visível no Ladder, a Pilha de chamadas acompanha os quadros e, enquanto o passo deixa o scan parcial, a planta, o relógio e as saídas físicas ficam congelados; só ao completar o scan as saídas são publicadas. Fora de pausa, os comandos ficam desabilitados no menu e a paleta explica que é preciso pausar antes. O **Passo** (`F10`) continua executando um scan inteiro.

Cada botão tem ícone, nome curto (some em janelas estreitas) e uma dica com o nome, uma frase e o atalho (ou "sem atalho direto"). **F1** sobre um botão, ou o botão direito → *O que é isto?*, abre a ficha do recurso; fora da barra, **F1** abre os atalhos. A barra de estado mostra o modo com LED, o perfil do CLP, a contagem de scans, as métricas reais medidas com relógio de parede (**Atual**, **Máx**, **Jitter**, **Ciclo** e **Estouros**, em âmbar quando algum scan estoura o ciclo), o aviso âmbar **Force ativo (N)** (um clique abre *Observação e força*), **Erros · Avisos** (um clique abre os diagnósticos), os controles de reprodução de cenário (**Cenário** / **Encerrar**) e, à direita da linha única ou na linha de baixo em janelas estreitas (com menos de 880 pontos disponíveis na barra), as métricas e os avisos. A dica das métricas traz o custo simulado do último scan e o limite do watchdog; sem um relógio de parede disponível, os campos de tempo aparecem como **—**.

| Antes | Depois |
|---|---|
| ![Barra antiga (claro)](images/barra-antes-claro.png) | ![Barra nova (claro)](images/barra-depois-claro.png) |
| ![Barra antiga (escuro)](images/barra-antes-escuro.png) | ![Barra nova (escuro)](images/barra-depois-escuro.png) |

Dica aberta sobre um botão (nome, uma frase, atalho e o caminho para a ficha) e aviso Force ativo na barra de estado:

| Claro | Escuro |
|---|---|
| ![Dica do botão Passo (claro)](images/barra-dica-claro.png) | ![Dica do botão Passo (escuro)](images/barra-dica-escuro.png) |
| ![Force ativo (claro)](images/barra-forcamentos-claro.png) | ![Force ativo (escuro)](images/barra-forcamentos-escuro.png) |

![Barra compacta, só ícones (claro)](images/barra-compacta-claro.png)
![Barra compacta, só ícones (escuro)](images/barra-compacta-escuro.png)

### Modo Industrial: vocabulário e organização por família

No modo Industrial, a tela acompanha o perfil do CLP escolhido: os títulos e rótulos curtos dos painéis (abas, **Diagnósticos**, **Paleta de instruções**, menus de painéis e contagens da barra de status), o cabeçalho de rede, as pastas de instruções e os mnemônicos usam os termos daquela família, com um destaque de cor discreto e sem logotipos ou artes de fabricante. Os endereços seguem o formato do perfil ativo, e os botões de instrução e a paleta **Ctrl+K** mostram os mnemônicos e as pastas da família; no SLC, as pastas aparecem como abas (Bit, Timer/Counter, Compare, Compute/Math…). O modo Educativo continua com os termos genéricos em português. As mensagens de erro, os textos explicativos longos, as dicas e as cartas continuam em português. A **Visão elétrica** fica neutra em todas as famílias: mantém o nome e os termos elétricos genéricos em português (Painel de comando, Diagrama de comando, Força, Rede 1), sem misturar termos de marca.

| Perfil | Rede | Painel de tags | Diagnósticos | Paleta de instruções | Exercício | Endereço de exemplo | Pastas da caixa de instruções |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Siemens (TIA) | Network 1 | Tag table | Diagnostics | Instructions | Exercise | I0.0 | Bit logic, Timer operations, Counter operations… |
| Allen-Bradley SLC 500 (RSLogix 500) | Rung 0000 | Data table | Diagnostics | Instructions | Exercise | I:0/0 | Bit, Timer/Counter, Compare, Compute/Math… |
| Mitsubishi (GX Works) | Ladder block 1 | Device table | Diagnostics | Instructions | Exercise | X0 / M0 | Contatos e bobinas, Temporizadores, Contadores… |
| WEG Clic02 | Rede 01 | Tabela de variáveis | Diagnósticos | Paleta de instruções | Exercício | I1 / Q1 | Contatos e saídas, Temporizadores, Contadores… |
| IEC 61131-3 | Network 1 | Variable table | Diagnostics | Instructions | Exercise | %IX0.0 | Bit logic, Timers, Counters, Comparators… |

| Siemens | Allen-Bradley SLC |
| --- | --- |
| ![Modo Industrial Siemens (claro)](images/marcas-siemens-claro.png) | ![Modo Industrial SLC (claro)](images/marcas-slc-claro.png) |
| ![Modo Industrial Siemens (escuro)](images/marcas-siemens-escuro.png) | ![Modo Industrial SLC (escuro)](images/marcas-slc-escuro.png) |

| Mitsubishi | WEG Clic02 | IEC |
| --- | --- | --- |
| ![Modo Industrial Mitsubishi (claro)](images/marcas-mitsubishi-claro.png) | ![Modo Industrial Clic (claro)](images/marcas-clic-claro.png) | ![Modo Industrial IEC (claro)](images/marcas-iec-claro.png) |
| ![Modo Industrial Mitsubishi (escuro)](images/marcas-mitsubishi-escuro.png) | ![Modo Industrial Clic (escuro)](images/marcas-clic-escuro.png) | ![Modo Industrial IEC (escuro)](images/marcas-iec-escuro.png) |

## Crie uma tag pelo teclado

Pressione **Ctrl+K**, digite **Nova tag** e tecle **Enter**. O painel **Tags** abre com o cursor em **Nome**, mesmo se estava minimizado. Digite o nome e pressione **Enter** para aceitar o endereço sugerido. Para escolher outro endereço, use **Tab**, digite o endereço e confirme com **Enter**.

## Copie, recorte, cole e duplique no Ladder

Selecione uma rede e use **Ctrl+C** para copiar, **Ctrl+X** para recortar, **Ctrl+V** para colar uma cópia logo abaixo da rede selecionada (com o comentário) e **Ctrl+D** para duplicar a rede. Para copiar e colar um elemento ou um ramo paralelo, use o botão direito na grade, o menu **Editar** ou a paleta **Ctrl+K** (*Copiar elemento*, *Colar elemento*, *Copiar ramo*, *Colar ramo*). A área de transferência interna funciona também no site; o texto copiado segue o formato Ladder da aba Texto. Se você colar um texto Ladder externo do mesmo perfil, ele entra abaixo da rede selecionada; texto com erro de sintaxe, instrução de outro perfil ou vazio é recusado sem alterar o projeto. Texto do perfil atual que passa na leitura mas tem erro de operando, aridade ou tag inexistente é colado como num editor industrial, fica marcado nos diagnósticos e mostra o aviso **Rede colada com N erro(s): primeiro erro**; erros que já existiam no projeto não entram na contagem. Recortar, colar e duplicar entram no histórico e podem ser desfeitos em um passo.

## Investigue uma mudança de sinal

Em **Observação e força** (**Ctrl+5**), o campo **Endereço ou símbolo** aceita também os nomes internos de um bloco de função (FB) listados no monitor. Por exemplo, digite `U1.T1.ET` e tecle **Enter** para observar o tempo decorrido do temporizador `T1` na instância `U1`. O monitor indica **Só leitura** nesses valores. Apenas entradas e saídas aceitam forçamento. Cada linha traz **Símbolo**, **Endereço**, **Tipo**, **Físico** (o valor real no campo), **Efetivo** (o valor que o programa enxerga, com a força aplicada) e **Force** (o valor forçado ativo, ou —); **Limpar todos**, no topo, solta todas as forças de uma vez e fica desabilitado quando não há nenhuma. Em faixas muito baixas, a busca e a tabela rolam juntas dentro do painel, sem esconder a tabela; em janelas extremas como 420×300, o painel mantém uma altura mínima por cima da área de trabalho para continuar alcançável.

O painel **Tabela de forçamentos** reúne todos os pontos forçados numa visão consolidada: colunas **Ativo** (marque **Sim** ou **Não** para habilitar ou desabilitar o ponto sem removê-lo), **Símbolo**, **Endereço**, **Tipo**, **Valor**, **Tempo** (instante virtual do forçamento ou da última reativação), **Motivo** editável e **Liberar**. O campo **Motivo** no topo define a anotação dos próximos forçamentos manuais (vazio usa **Manual**); **Ativar todos**, **Desativar todos** e **Limpar todos** atuam sobre a tabela inteira, e o aviso **Force ativo (N)** da barra de status abre este painel. Forçamentos desativados continuam visíveis na tabela, mas não são aplicados e não contam em **N**.


1. Use **Ctrl+F** para localizar uma tag ou endereço. **Enter** e **Shift+Enter** percorrem os resultados. Clique em uma rede no **Mapa** para navegar até ela. **Ctrl+K** abre a paleta de comandos.
2. Passe o mouse sobre um endereço no Ladder e observe os destaques na planta e na legenda do gráfico. No **Diagrama de bits**, clique no nome do sinal para ir à rede correspondente.
3. Ative **Fases** (botão da barra ou **Depurar → Fases do scan**) e use **Próx. fase** para acompanhar um ciclo de execução. Compare a imagem interna com o valor de campo antes e depois da publicação das saídas.
4. Clique na onda do **Diagrama de bits** ou no gráfico de **Tendências** para inspecionar o Ladder. A bancada pausa a execução e guarda até 600 amostras, inclusive durante quedas de energia. Use as setas para percorrê-las e **Voltar ao presente** para sair da inspeção.

O painel **Tendências** funciona como osciloscópio: **Janela** escolhe a base de tempo (1, 2, 5, 10 ou 15 s), **Disparo** escolhe entre Livre, Subida (0→1) e Descida (1→0), **Canal** escolhe o sinal e **Nível** define o limiar dos sinais analógicos. Ao disparar, o traço congela com a marca **Disparo** e o botão **Rearmar** volta a armar a captura; **Limpar traço** apaga as amostras do gráfico sem parar o CLP, que segue rodando. O buffer guarda até 1.500 amostras por canal, então em scans muito rápidos as janelas maiores mostram só o trecho disponível nesse histórico.

A linha do tempo guarda cópias completas do estado do CLP, então o custo de memória cresce com o tamanho do programa: cada amostra ocupa aproximadamente 100 a 150 KB (cerca de 103 KB numa aula de 5 redes e 147 KB num projeto de 800 tags e 288 redes). Com as 600 amostras cheias, isso fica em torno de 60 a 90 MB no app nativo em projetos grandes; o uso se estabiliza quando a linha do tempo enche e não cresce depois. No navegador, o custo acompanha o tamanho do programa e também para ao atingir as 600 amostras.

## Pratique e guarde o progresso

Em **Aprender → Trilha de aulas**, **Abrir** mostra a solução da aula e **Praticar** começa com o programa em branco. Em **Exercício → Verificar e dicas**, clique em **Verificar**. Se alguma condição falhar, **Pedir dica** revela pistas em níveis.

| Estrelas | Critério da aula |
| --- | --- |
| ★ | Passar nas verificações da aula |
| ★★ | Passar sem bobinas duplicadas |
| ★★★ | Cumprir os critérios anteriores usando no máximo duas instruções a mais que a solução de referência |

Em **Aprender → Desafios**, ao cumprir todos os requisitos, a linha ao lado de **Avaliar** mostra **Desafio concluído** com as estrelas conquistadas; pedir dica ou passar do limite de instruções reduz as estrelas.

Em **Exercício → Cenário**, monte eventos e verificações para o seu próprio projeto sem editar TOML ou RON: escolha a duração, a seed, a ação, o alvo, o valor ou a falha de cada evento e a expressão de cada verificação. O botão **Verificar** roda as verificações e o botão **Reproduzir cenário** reinicia a simulação aplicando os eventos nos tempos definidos.

Em **Exercício → Caça-falhas**, escolha uma seed e inicie a rodada. A mesma seed na mesma planta repete a falha. Os controles de resposta (porta, tipo de falha e os botões de enviar/revelar) ficam na primeira linha do painel, visíveis mesmo com a faixa inferior curta (920×620 ou 800×600); a seed, o tempo e o resultado ficam logo abaixo, com rolagem. Investigue os sinais e envie o diagnóstico. O tempo virtual, os forçamentos e os erros de diagnóstico reduzem a pontuação. Trocar o perfil do CLP no meio da rodada pede confirmação; qualquer recompilação do programa, como editar o Ladder e colocar em RUN ou usar **Projeto → Validar e compilar**, encerra o Caça-falhas e mostra um aviso em português explicando o motivo.

A bancada guarda o maior número de estrelas que você conquistou em cada aula e desafio, além do recorde do Caça-falhas. O progresso é salvo assim que a pontuação melhora.

Cerca de cinco segundos depois de uma alteração, procure **Rascunho salvo** na barra de estado. O rascunho inclui até o texto que você ainda não conseguiu aplicar. Ao reabrir a bancada, escolha **Recuperar sessão** ou **Descartar**. Descartar o rascunho preserva as estrelas. Para guardar o projeto em arquivo, corrija o texto pendente e use **Ctrl+S**.

### Tela de aulas e Validar Solução

**Aprender → Tela de aulas** (ou `Ctrl+K` → *Tela de aulas: Validar Solução e trilha*) abre a janela **Tela de aulas**, que lê o catálogo declarativo de `clp_scenario::lesson` (formato `.toml` da F5). Quando a trilha tem aulas próprias, a lista mostra só a trilha; **Ver todas as aulas** inclui o acervo convertido (aulas guiadas, desafios e mini-aulas). Se você abrir a tela com uma aula convertida carregada, ela já aparece junto do acervo completo. Sem aulas de trilha publicadas, a janela já mostra o acervo convertido com uma nota explicando.

À esquerda fica a lista de aulas com categoria, nível e estrelas já ganhas; à direita, o detalhe da aula selecionada: título, objetivo, resumo teórico, bornes e sinais, dicas progressivas (**Pedir dica**, uma por vez) e a lista de **Cenários de teste**. Cada cenário mostra **PASSOU** ou **FALHOU** depois da validação; nos reprovados aparecem a `falha_msg`, cada verificação reprovada de `ScenarioResult.failures` (mensagem, condição esperada, valor observado e horário da falha) e as `dicas` do cenário. O botão **Validar Solução**, fixo no rodapé do detalhe junto de **Praticar do zero** e **Abrir solução**, usa o motor oficial (`LessonSpec::validate_solution_with_hints`), que roda cada cenário no relógio virtual sem parar nem alterar a simulação ao vivo; cada cenário reprovado mostra a `falha_msg`, a nota das verificações, o horário virtual da primeira falha e as verificações estruturadas. Cada validação vira uma tentativa no progresso versionado (`record_lesson_validation`): 3★ sem dicas, 2★ com uma dica aberta, 1★ com duas ou mais e 0★ enquanto algum cenário falhar; mudar o programa depois invalida o resultado exibido até validar de novo. **Praticar do zero** carrega a planta, o painel, a fiação e as tags da aula no perfil atual com o programa em branco (`practice_starter_in`, mesmo quando a aula define código inicial) no modo exercício e **Abrir solução** carrega a solução de referência no perfil atual; a janela continua aberta para você validar enquanto edita.

### Limites da versão web

- **Tamanho da tela.** Use um computador ou tablet na horizontal com pelo menos **920 × 620 px** de área útil no navegador. Em janelas menores ou com zoom do navegador (125%/150%), um aviso aparece acima da bancada na largura real da tela e fora do palco que rola: arraste para o lado (ou use a roda/faixa horizontal) para alcançar o painel Planta e role a página para cima/baixo quando a altura não couber, sem faixa vazia; um toque curto continua acionando os comandos. No celular (por exemplo, 390×844 em pé ou 844×390 deitado), o layout acompanha a largura do aparelho (sem rolagem lateral da página) e a bancada de 920 px rola dentro do próprio palco, então o aviso não some ao arrastar para o lado; a dica só menciona “ou para cima” quando a página realmente transborda na vertical. Janelas flutuantes, diálogos, menus e o menu de contexto do Ladder ficam sempre dentro da parte visível da fatia do palco, limitam o tamanho a ela e rolam por dentro quando o conteúdo não cabe; se você rolar a bancada para o lado, eles acompanham a parte visível.
- **Rascunho entre abas.** As abas do mesmo site e perfil do navegador compartilham um único rascunho. Edite em uma por vez. Se você escolher **Descartar** em outra aba, a aba com alterações pendentes recria o rascunho ao voltar a ela ou na próxima verificação, a cada cinco segundos. Se outra aba já gravou um rascunho diferente, a verificação preserva essa cópia e o aviso **Rascunho salvo** desaparece da aba anterior.
- **Dados locais.** Você pode perder o progresso e o rascunho ao limpar os dados do site ou fechar uma sessão privada. Bloqueios de armazenamento ou falta de espaço podem impedir a gravação. Use **Ctrl+S** e confira o arquivo `.ron` baixado antes de fechar a aba.
- **Leitores de tela.** O navegador apresenta a bancada como uma área de desenho (canvas). Menus, botões, rótulos, aulas e cartas ainda não aparecem como itens individuais para leitores de tela. O leitor pode anunciar apenas a área de desenho ou um campo sem nome, mesmo quando você usa os atalhos do teclado.

## Visão elétrica

A planta mostra o processo; a **Visão elétrica** mostra o que um eletricista veria no painel, com as mesmas tags da planta e do Ladder. Abra pelo botão **Visão elétrica** do painel Planta, por **Exibir → Painéis** ou por `Ctrl+K` (*Painel: Visão elétrica*). Ela tem até três abas:

- **Painel de comando**: botoeiras, chaves, sensores e relé térmico entre o +24 V e os bornes de entrada do CLP; contator, sinaleiros e solenoides entre os bornes de saída e o 0 V. O fio acende exatamente quando o sinal vale 1, e o contato é desenhado fechado exatamente nesse caso. Por isso a **parada de emergência** (contato NF, a única que repousa em 1) aparece fechada em repouso e **aberta quando é acionada**. Em `stop` e `thermal` a planta manda 1 quando o botão é apertado ou o térmico dispara; eles são desenhados como contatos NA que fecham nesse momento (o térmico como contato auxiliar 97-98 com a tira de bimetal), e o Ladder usa `NC(STOP)` e `NC(THERMAL)` para ler "não apertado".
- **Diagrama de comando**: o programa Ladder redesenhado como diagrama de relés, com contatos NA/NF e bobinas. O fio acende onde há energia no scan atual, então dá para comparar, rede por rede, a lógica de relé com a lógica do CLP.
- **Força**: só nas plantas que têm contator principal (a saída `main`), como Partida direta, Estrela-triângulo, Painel de comando e Diagnóstico da partida. Nas outras, como Tanque, Elevador e Portão, a aba não aparece. Disjuntor-motor Q1, contator K1, relé térmico F1 e o motor, com os símbolos da IEC 60617 (contato com a cruz do disjuntor, o semicírculo do contator, a caixa com bimetal do térmico). As três fases chegam aos terminais U1, V1 e W1 do motor. Na estrela-triângulo o motor tem seis terminais (U1 V1 W1 / W2 U2 V2): K3 liga U1-W2, V1-U2 e W1-V2 (triângulo) e K2 une W2, U2 e V2 (ponto da estrela, que fica apagado enquanto não passa corrente). O desenho encolhe para caber no painel (até 60 %) e, abaixo disso, o painel rola.

Passar o mouse num dispositivo acende a mesma tag no Ladder e nas outras vistas. Clicar numa botoeira a pressiona por um instante, como na planta; chaves de duas posições e seletoras alternam. Clicar numa rede do diagrama de comando leva o editor até ela.

![Painel de comando da partida direta (claro)](images/eletrica-controle-claro.png)
![Diagrama de comando equivalente ao Ladder (escuro)](images/eletrica-comando-escuro.png)
![Circuito de força da partida estrela-triângulo (claro)](images/eletrica-forca-claro.png)

## Bornes 24 V

O painel **Bornes 24 V** mostra a régua entre a planta e o CLP a partir do estado elétrico da planta (`Engine::terminal_state()`). Abra por **Exibir → Painéis → Bornes 24 V**, pelo botão **Bornes 24 V** do painel E/S ou por `Ctrl+K` (*Painel: Bornes 24 V*). Como a Visão elétrica, o painel nasce oculto e é acoplável.

No topo, a faixa do barramento **+24 V** acende em âmbar quando a fonte está energizada e mostra a tensão da fonte; no rodapé fica o **retorno 0 V**. Entre as duas ficam os cartões das **entradas** e das **saídas** ligadas à planta. Cada cartão traz o LED do fio energizado, o nome e o endereço do CLP, o dispositivo de campo (botoeira, emergência com trava, seletor, sensor PNP/NPN, fim de curso, relé térmico, bobina, sinaleiro, buzina, solenoide ou atuador analógico), o contato físico **NA/NF** com o estado aberto/fechado, a tensão e, quando houver, a falha ativa e o aviso **Intertravamento aberto** (o contato NF físico em série impede a bobina de energizar mesmo com o CLP comandando).

Nas entradas, os botões **NA** e **NF** mudam o contato físico do borne: em botoeiras, emergência e sensores PNP/NPN isso inverte o campo elétrico e a leitura no próximo scan (um contato NF em repouso fica fechado e em 24 V; acionado, abre e cai a 0 V). O menu **Falha do borne** injeta **Fio rompido**, **Curto a 24 V** ou **Sensor travado** nas entradas (nas saídas, **Fio rompido** e **Curto a 24 V**); **Normal** retira a falha. Cada injeção ou retirada entra no painel **Eventos** e a falha ativa aparece em vermelho no cartão e na barra de estado. Durante o **Caça-falhas**, o painel mostra apenas o aviso de que a falha oculta está protegida, como o painel Falhas.

## Árvore de POUs

O painel **Árvore de POUs** mostra a organização do projeto aberto usando `Project::all_pous()`: o programa principal `Main` (Ladder ou Texto Estruturado), uma eventual entrada `Main_ST` quando o projeto tem Ladder e ST no programa principal, os blocos de função (`FB`) e as funções (`FC`) do usuário. Abra por **Exibir → Painéis → Árvore de POUs** ou por `Ctrl+K` (*Painel: Árvore de POUs*). Como a Visão elétrica e os Bornes 24 V, o painel nasce oculto e é acoplável.

Cada POU aparece com o tipo (`PROGRAM`, `FB` ou `FC`), a linguagem do corpo e, ao abrir os detalhes, o comentário, a interface declarada por seção (`VAR_INPUT`, `VAR_OUTPUT`, `VAR_IN_OUT`, `VAR`, `VAR_TEMP`) com tipo e valor inicial, o resumo do corpo e as chamadas Ladder `USE` (instância e tipo do bloco) e `FC`. Blocos de função mostram também as instâncias compiladas no projeto (`U1 · DB1`, com a contagem de campos, timers e contadores). Clique no nome para recolher ou abrir os detalhes; em `Main`/`Main_ST`, **Abrir no editor** leva à página correspondente. O painel é só de leitura: a edição de POUs do usuário fica no arquivo `.clpsim` e no modelo do projeto, e um projeto sem POUs do usuário mostra apenas o programa principal com uma nota explicativa.

## Diagnóstico da CPU

O painel **Diagnóstico da CPU** mostra os últimos 128 eventos registrados pelo CLP no anel determinístico de `Simulation::diagnostics()`: transições de modo, pausa e passo, falhas de watchdog ou aritméticas, estouros de scan, recusas de edição online, forçamentos, troca de backend e erros Modbus. Abra por **Exibir → Painéis → Diagnóstico da CPU** ou por `Ctrl+K` (*Painel: Diagnóstico da CPU*); como a Visão elétrica e os Bornes 24 V, ele nasce oculto e é acoplável. Os eventos aparecem do mais novo para o mais antigo com o **relógio virtual** em segundos (`t = 0.010 s`), o número de scans, a classe, o código e a mensagem.

Os filtros **Todos**, **Info**, **Aviso** e **Falha** mostram a contagem de cada classe e escondem as demais sem parar o CLP. Quando o evento tem origem, a linha mostra a rede (numerada a partir de 1), a linha do texto ou o endereço; clicar num evento com rede leva a grade do Ladder àquela rede, e clicar num evento com linha abre a aba Texto ou Texto Estruturado e posiciona o cursor na linha. Eventos sem origem, como a troca de modo ou um forçamento, ficam só no histórico.

## Alarmes

O painel acoplável **Alarmes** mostra os objetos de alarme do projeto em linhas que quebram conforme a largura do painel: prioridade, nome, mensagem, estado, tag booleana e os tempos de ativação e reconhecimento no relógio virtual (por exemplo, Ativado em 00:12.345 · reconhecido em 00:15.000), sem depender de passar o mouse. A lista fica em `Project.alarms` no `.clpsim` (formato v4, que aceita v1, v2 e v3, omitida quando vazia). Abra por **Depurar → Alarmes**, **Exibir → Painéis → Alarmes** ou **Ctrl+K**; como Diagnósticos, ele nasce oculto. **Reconhecer** e **Reconhecer todos** limpam a pendência sem apagar o alarme enquanto a condição existir. O histórico reverso registra Ativado, Reconhecido e Normalizado com o tempo virtual, limitado a 256 eventos; **Limpar histórico** apaga só os eventos registrados, sem alterar os estados dos alarmes. **Configurar alarmes…** abre a janela **Lista de alarmes** para editar nome, mensagem, tag e prioridade, adicionar/remover e aplicar a lista validada; se a validação recusar algum campo, como uma tag inexistente ou não booleana, a mensagem aparece na própria janela e nada é aplicado. Trocar a lista em um CLP em RUN é recusado pelo hot-swap: pare o CLP ou use o modo offline e baixe o projeto; baixar ou carregar o projeto fecha a janela de edição.

O painel acoplável **Pilha de chamadas** mostra os quadros ativos do scan pausado, da `Main` até a rotina mais interna, usando `Plc::call_stack()`. Cada linha traz o nome da rotina (`SUBROUTINE`, instância de FB ou POU), a rede da chamada, a rede de retorno e a rede atual, com o quadro atual destacado. Clique num quadro para selecionar e rolar o Ladder até a rede correspondente quando ela existe no diagrama principal; quadros de POU ou Texto Estruturado sem rede no diagrama só exibem nome e origem. Abra por **Depurar → Pilha de chamadas**, **Exibir → Painéis → Pilha de chamadas** ou por `Ctrl+K` (*Painel: Pilha de chamadas*); sem atalho novo, ele nasce oculto e é acoplável. Entre scans (CLP parado, rodando sem breakpoint ou após concluir um passo) o painel explica que não há chamada ativa; em janelas baixas o cabeçalho fica fixo e a lista rola.

## Modo da interface: Educativo ou Industrial

A primeira vez que o app abre ele pergunta como você quer começar; a escolha fica guardada e muda a qualquer hora em **Exibir → Modo da interface** ou por `Ctrl+K` (*Modo Educativo*, *Modo Industrial*). Os dois modos têm os mesmos comandos, painéis, atalhos e programas; muda só o quanto a tela explica.

| | Educativo (padrão) | Industrial |
|---|---|---|
| Barra de ferramentas | ícone e nome em cada botão | só ícones |
| Dicas ao passar o mouse | nome, explicação, atalho e como abrir a ficha | nome e atalho |
| Instruções da paleta | ícone **?** no canto e dica longa | sem **?**, dica curta |
| Textos explicativos nos painéis | sim | não |
| Tutorial na primeira abertura | sim | não |
| Valores ao vivo no Ladder | sim, com o programa em RUN | sim, com o programa em RUN |

Nada some de verdade: no Industrial as fichas continuam em **F1**, no botão direito e em **Aprender**, e o **?** ao lado do seletor de instrução some (a ficha da instrução continua em **F1** e em **Aprender**). Projetos salvos não guardam o modo, então qualquer projeto abre nos dois.

![Modo Educativo (claro)](images/modo-educativo-claro.png)
![Modo Industrial (claro)](images/modo-industrial-claro.png)
![Modo Educativo (escuro)](images/modo-educativo-escuro.png)
![Modo Industrial (escuro)](images/modo-industrial-escuro.png)

## Cartas de instrução e equipamentos

Cada instrução da paleta e cada equipamento da planta têm uma carta no estilo de carta de jogo: clique no **?** do botão da instrução (ou use o botão direito sobre ele), no **?** do diálogo de edição ou de **Propriedades**, ou clique num equipamento desenhado na planta. A ficha mostra o símbolo desenhado, o resumo, a descrição para iniciante, entradas/saídas/parâmetros, o diagrama de tempo animado do exemplo, erros comuns e a aba **Em cada marca** com as formas em IEC, Siemens, SLC, Mitsubishi e CLIC, com o perfil ativo em destaque.

A **Coleção de cartas** fica em **Aprender → Coleção de cartas** (ou **Ctrl+K → Abrir biblioteca de cartas**) e traz busca e filtro por categoria. O botão **Experimentar** abre o exemplo da carta num projeto novo editável no perfil ativo (com queda para IEC quando necessário). A ficha fecha pelo **×** ou **Esc**.

Os botões da barra e os comandos dos menus também têm cartas na categoria **Botões e recursos do app**: a arte mostra o botão real com o ícone e o rótulo, ou o item de menu com o atalho, e as seções são **Como usar**, **O que acontece** e **Atalho e onde fica**, além dos erros comuns. O botão **Mostrar na tela** fecha a ficha e destaca por dois segundos o botão ou menu correspondente. Pressione **F1** com o mouse sobre um botão da barra (ou use o botão direito → **O que é isto?**) para abrir a carta daquele botão específico; nos comandos de menu e nos demais lugares, a carta correspondente está na coleção e na paleta **Ctrl+K**.

![Biblioteca de cartas, tema claro](images/cartas-biblioteca-claro.png)
![Biblioteca de cartas, tema escuro](images/cartas-biblioteca-escuro.png)
![Carta de instrução: contato NA (claro)](images/cartas-detalhe-claro.png)
![Carta de instrução: contato NA (escuro)](images/cartas-detalhe-escuro.png)
![Aba Em cada marca: TON (claro)](images/cartas-marcas-claro.png)
![Aba Em cada marca: TON (escuro)](images/cartas-marcas-escuro.png)
![Carta de equipamento: válvula solenoide (claro)](images/cartas-equipamento-claro.png)
![Carta de equipamento: válvula solenoide (escuro)](images/cartas-equipamento-escuro.png)
![Carta de recurso: comando Passo (claro)](images/cartas-recurso-claro.png)
![Carta de recurso: comando Passo (escuro)](images/cartas-recurso-escuro.png)
![Carta de recurso: comando de menu Salvar como (claro)](images/cartas-recurso-menu-claro.png)
![Carta de recurso: comando de menu Salvar como (escuro)](images/cartas-recurso-menu-escuro.png)

## Tours guiados e mini-aulas

![Tour guiado Seu primeiro programa destacando o contato NA (claro)](images/tour-guiado-claro.png)
![Mini-aula do tanque destacando sensores e atuadores da aba Tags (escuro)](images/mini-aula-escuro.png)

## Hardware e rack

Em **Projeto → Hardware e rack…** (ou **Ctrl+K** → *Hardware e rack…*) fica a janela flutuante **Hardware e rack**, com o perfil do CLP ativo, nome do rack, resumo de consumo (limite de 800 mA) e canais por área. Cada módulo instalado aparece num cartão com slot (1 a 8), modelo do catálogo (`di8`, `di16`, `do4`, `do8`, `ai2`, `ai4` ou `ao4`), faixa de endereços resolvida no dialeto do perfil e parâmetros de canal: filtro de 1 a 100 ms nas entradas digitais e faixa `0-10 V`, `4-20 mA` ou `0-20 mA` nos canais analógicos. **Adicionar módulo** ocupa o primeiro slot livre, **Remover** tira o módulo do cartão, **Aplicar configuração** valida o rack e o uso atual de tags e fiação antes de gravar no projeto e **Remover configuração** apaga o rack. Erros de validação e conflitos aparecem por texto no próprio diálogo, e ações desabilitadas explicam o motivo; o corpo rola e os botões ficam fixos no rodapé. Fechar com alterações ainda não aplicadas pergunta se devem ser descartadas. Aplicar altera o hardware do projeto: em RUN, no modo online, o CLP volta para PROGRAM e o novo rack só passa a valer no CLP depois de baixar o projeto; no modo offline a alteração fica no projeto local até o download. **Baixar para o CLP** e **Carregar do CLP** fecham a janela e descartam o rascunho aberto, para um rascunho antigo não sobrescrever o projeto recém-carregado.
