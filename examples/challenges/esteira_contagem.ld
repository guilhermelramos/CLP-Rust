{ NO(START) | NO(BELT) } NC(STOP) NC(THERMAL) NC(C1.Q) COIL(BELT) // Esteira com selo, para ao contar 4 boas
NO(DEFECT) COIL(REJECT) // Desvia a peça com defeito
NO(EXIT) CTU(C1, 4, STOP) // Conta as peças boas que passam pela saída
