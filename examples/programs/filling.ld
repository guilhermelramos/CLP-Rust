{ NO(START) | NO(RUN) } NC(STOP) NC(C0) COIL(RUN) // Liga a linha e para ao fechar o lote
NO(RUN) { NC(PRESENT) | NO(FILLED) } COIL(BELT) // A esteira anda, mas para sob o bico até encher
NO(RUN) NO(PRESENT) NC(FILLED) COIL(VALVE) // Enche a garrafa sob o bico
P(FILLED) CTUD(C0, 4, $OFF, STOP) // Conta garrafas cheias; STOP zera o lote
NO(C0) COIL(BATCH) // Lote completo
