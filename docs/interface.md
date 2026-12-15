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

- Aço `#16354B` identifica a barra de operação. Papel `#FAFCFD` e traço `#B9CEDA` separam o desenho da grade. Verde-petróleo `#007E6D` indica continuidade. Âmbar `#A85800` identifica forçamento. Vermelho `#BD3245` sinaliza falha ou parada.
- DejaVu Sans nos títulos ajuda a distinguir as áreas. Ubuntu nos controles e Hack nos endereços separam instruções de valores. O código e os estados também usam texto e formas.
- Os controles são nativos do egui. O painel inferior é redimensionável. A grade rola nas duas direções. Em janela estreita a planta pode ser recolhida.
- A revisão do fluxo preservou o espaço dos contatos. A faixa inferior reúne os diagnósticos em abas. O desenho da planta mostra a posição de cada componente.
