{ NO(START) | NO(MAIN) } NC(STOP) NC(THERMAL) COIL(MAIN) // Comando geral
NO(MAIN) TON(T0, T#2s) // Aceleração em estrela
NO(MAIN) NC(T0) NC(DELTA) COIL(STAR) // Contator estrela
NO(MAIN) NO(T0) TON(T1, T#300ms) // Intervalo de transição
NO(MAIN) NO(T1) NC(STAR) COIL(DELTA) // Fechamento em triângulo
NO(RUNNING) COIL(RUN_LAMP) // Lâmpada de motor em marcha, comandada pelo retorno de rotação
