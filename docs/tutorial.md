# Sua primeira aula no clpsim

## Partida direta em cinco minutos

Se o tutorial interativo estiver aberto, use **Pular tutorial** para seguir o roteiro abaixo. Para revê-lo depois, abra **Aprender → Tutorial interativo**.

1. No seletor de aulas, escolha **Partida direta**. Clique em **Partida** na aba **Planta**. A saída `KM` continua ligada depois de soltar `START` porque o contato de realimentação mantém o caminho energizado.
2. Clique em **Parada** e veja o selo cair. Abra **Diagrama de bits** para comparar a duração dos dois comandos e a saída.
3. Selecione a rede e pressione **F9**. Coloque a chave em **RUN** (ou **F5**). A pausa acontece antes da rede. **F10** termina o scan e publica as saídas. Remova o ponto com **F9**.
4. Em **Exercício**, clique em **Começar com programa em branco** e depois em **Verificar**. Leia a primeira falha, o tempo e os valores observados. Use **Pedir dica** para receber uma pista de cada vez. A verificação executa uma cópia nova do cenário.
5. Em **Texto**, insira a rede abaixo, clique em **Aplicar texto** e repita **Verificar**. As seis verificações devem passar. Abra **Aprender → Trilha de aulas** para conferir as estrelas da aula. Use **Ctrl+S** para guardar o projeto RON.

```text
{ NO(START) | NO(KM) } NC(STOP) NO(PERMIT) NC(THERMAL) COIL(KM) // Partida com selo
```

O caminho paralelo entre chaves reúne START e KM. STOP e THERMAL são contatos NF no programa. Na grade, insira o primeiro contato NA (o primeiro ícone da paleta, `─| |─`), selecione-o e clique em **+ Ramo**. Preencha o segundo caminho com KM. Use **Editar → Ramo → Selecionar junção** antes de adicionar os contatos em série após o paralelo. Arraste um elemento para movê-lo. O painel **Tags** mostra os endereços e **Projeto → Fiação da planta** permite alterar a fiação.

### Conferir o exemplo mínimo

O comando `demo` isola START, STOP e a bobina do exemplo de quatro scans. Os dois programas estão em [Siemens](../examples/programs/seal_siemens.ld) e [Mitsubishi](../examples/programs/seal_mitsubishi.ld).

| Scan | START | STOP | Q0.0 ou Y0 | O que observar |
| --- | --- | --- | --- | --- |
| 1 | 1 | 0 | 1 | Partida |
| 2 | 0 | 0 | 1 | Selo |
| 3 | 0 | 1 | 0 | Parada |
| 4 | 1 | 1 | 0 | STOP prevalece |

### Diagnóstico

Escolha **Diagnóstico da partida** e clique em **Reproduzir cenário**. A 0,1×, compare a imagem `KM` com `port.main` e o retorno `RUNNING` no trace. Aos 500 ms, a bobina está ligada e o contator não responde. Aos 1.800 ms, o fio rompido derruba apenas a leitura do retorno. A rotação física continua em `state.rpm`.

Na aba **Falhas**, aplique ou retire uma falha durante a execução. Em **Observação e força**, adicione endereços, force valores (0, 1 ou número) e libere com **Liberar**, compare imagem e campo e use **Liberar todas as forças** ao terminar. **Eventos** mostra comandos, falhas e erros. Para repetir o roteiro desde o início, clique em **Reproduzir cenário**.

![Estrela-triângulo com tempos de transição e diagrama dos bits](images/star_delta.png)


[Voltar à apresentação](../README.md)
