# Bancada de programação

O desenho parte do esquema elétrico. Os barramentos e as posições de contato alinham as redes à esquerda. A planta fica à direita, com seus comandos ao alcance do mouse. O painel inferior compartilha a escala de tempo das medições.

```text
+ clpsim   Arquivo   [Aula]   Simulação          Executar Pausa Passo Parar +
| Programa   Ladder   Texto   Símbolos          | Planta    E/S    Falhas  |
| contatos   bobinas   ramos    blocos         |                          |
| 01  |-----[ ]---------[/]---------( )---|    | desenho físico e leituras |
|     |--+--[ ]--+                        |    |                          |
| 02  |  +--[ ]--+------------------( )---|    | botões e potenciômetros   |
| + Rede                                       |                          |
+ Tendências   Bits   Observação e força   Eventos   Exercício ------------+
| tempo virtual e diagnóstico                                               |
+---------------------------------------------------------------------------+
```

- No tema claro, aço `#16354B` identifica a barra de operação, papel `#FAFCFD` e traço `#B9CEDA` separam o desenho da grade, verde-petróleo `#007E6D` indica continuidade, âmbar `#A85800` identifica forçamento e vermelho `#BD3245` sinaliza falha ou parada. O seletor de tema no cabeçalho e em **Simulação → Tema** alterna claro, escuro ou seguir o sistema; a paleta escura usa superfícies `#182029`, papel `#121921` e texto `#E4EDF5`.
- A paleta de instruções usa ícones vetoriais desenhados no mesmo alinhamento da grade: contatos NA/NF, bordas P/N e bobinas com marcas S/R. Os blocos TON, TOF, TP, RTO, TONR, CTU, CTD e CTUD mostram tempo ou contagem e uma barra de progresso ET/PT ou CV/PV enquanto o CLP está em RUN.
- Na planta, os comandos da barra lateral são pulsadores redondos (verde NA, vermelho NF) e o desenho aceita clique e arraste nas zonas de toque, nos sliders e na seletora; os controles mantidos continuam na aba E/S. Partículas, movimentos e falhas visuais (fio rompido, cadeado, sobrecarga e queda de energia) seguem o tempo virtual. As ondas da buzina não usam relógio do sistema.
- **Ampliar** (barra lateral ou menu Simulação) abre a planta numa janela flutuante e **Tela cheia** ocupa a tela toda (Esc volta). Ctrl + roda do mouse dá zoom, arrastar o fundo move e duplo clique ajusta. Os rótulos `TAG · endereço` mostram, em cada sensor (azul) e atuador (laranja), como ele aparece no programa; passar o mouse num equipamento destaca as redes do Ladder que o usam, e passar o mouse num contato acende o equipamento.
- DejaVu Sans nos títulos ajuda a distinguir as áreas. Ubuntu nos controles e Hack nos endereços separam instruções de valores. O código e os estados também usam texto e formas.
- Os controles são nativos do egui. O painel inferior é redimensionável. A grade rola nas duas direções. Em janelas com menos de 1280 pontos de largura, os controles de execução aparecem abaixo dos menus. Para liberar espaço no editor, use **Ocultar planta**.
- Todos os painéis laterais e inferiores são acopláveis: arraste a aba para reordenar ou soltar ao lado de outro painel, feche com o **x** da aba, minimize com o **–** (a aba vira uma etiqueta na faixa *Minimizados*) e traga de volta em **Simulação → Painéis**. Atalhos: Ctrl+1 Planta, Ctrl+3 Tags, Ctrl+4 Propriedades, Ctrl+5 Observação e força, Ctrl+6 Tendências, Ctrl+7 Diagrama de bits, Ctrl+8 Diagnósticos, Ctrl+9 Eventos. O layout é lembrado entre sessões; **Restaurar layout padrão** desfaz tudo.

![Painéis no arranjo padrão (claro)](images/paineis-padrao-claro.png)
![Painéis personalizados: Eventos ao lado dos monitores, Diagrama de bits minimizado (escuro)](images/paineis-personalizado-escuro.png)

## Investigue uma mudança de sinal

1. Use **Ctrl+F** para localizar uma tag ou endereço. **Enter** e **Shift+Enter** percorrem os resultados. Clique em uma rede no **Mapa** para navegar até ela. **Ctrl+K** abre a paleta de comandos.
2. Passe o mouse sobre um endereço no Ladder e observe os destaques na planta e na legenda do gráfico. No **Diagrama de bits**, clique no nome do sinal para ir à rede correspondente.
3. Ative **Fases** e use **Próx. fase** para acompanhar um ciclo de execução. Compare a imagem interna com o valor de campo antes e depois da publicação das saídas.
4. Clique na onda do **Diagrama de bits** ou no gráfico de **Tendências** para inspecionar o Ladder. A bancada pausa a execução e guarda até 600 amostras, inclusive durante quedas de energia. Use as setas para percorrê-las e **Voltar ao presente** para sair da inspeção.

## Pratique e guarde o progresso

Em **Trilha**, **Abrir** mostra a solução da aula e **Praticar** começa com o programa em branco. Em **Exercício → Verificar e dicas**, clique em **Verificar**. Se alguma condição falhar, **Pedir dica** revela pistas em níveis.

| Estrelas | Critério da aula |
| --- | --- |
| ★ | Passar nas verificações da aula |
| ★★ | Passar sem bobinas duplicadas |
| ★★★ | Cumprir os critérios anteriores usando no máximo duas instruções a mais que a solução de referência |

Em **Exercício → Caça-falhas**, escolha uma seed e inicie a rodada. A mesma seed na mesma planta repete a falha. Investigue os sinais e envie o diagnóstico. O tempo virtual, os forçamentos e os erros de diagnóstico reduzem a pontuação.

A bancada guarda o melhor resultado de cada aula e o recorde do desafio. O salvamento automático mantém um rascunho local, inclusive do texto ainda inválido. Na abertura seguinte, escolha recuperar ou descartar o rascunho. Use **Ctrl+S** para salvar o projeto em um arquivo RON.
