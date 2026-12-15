{ NO(REMOTE) | NO(GO_OPEN) | NO(CAR) NO(CLOSING) } NC(OPENED) COIL(GO_OPEN) // Abre por controle ou reverte ao detectar o carro no feixe
NO(OPENED) TON(T0, T#3s) // Tempo com o portão aberto
{ NO(T0) | NO(GO_CLOSE) } NC(CAR) NC(CLOSED) NC(GO_OPEN) COIL(GO_CLOSE) // Fechamento automático
NO(GO_OPEN) NC(GO_CLOSE) NC(OPENED) COIL(OPENING) // Motor de abertura
NO(GO_CLOSE) NC(GO_OPEN) NC(CLOSED) COIL(CLOSING) // Motor de fechamento
{ NO(OPENING) | NO(CLOSING) } COIL(LAMP) // Sinaleira acesa em movimento
