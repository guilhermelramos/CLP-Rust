{ NO(START) | NO(BELT) } NC(STOP) NC(THERMAL) COIL(BELT) // Acionamento da correia
NO(ENTRY) CTU(C0, 5, STOP) // Conta peças detectadas na entrada
NO(BELT) NO(DEFECT) TP(T0, T#250ms) COIL(REJECT) // Desvio da peça com defeito
NO(EXIT) CTU(C1, 4, STOP) // Conta as peças aprovadas
