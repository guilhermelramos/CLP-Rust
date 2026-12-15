{ NO(START) | NO(AUTO) } NC(STOP) COIL(AUTO) // Habilitação geral
NO(AUTO) { NO(LOW) | NO(PUMP) } NC(HIGH) COIL(PUMP) // Enche até o nível alto
NO(AUTO) NC(PUMP) COIL(VALVE) // Escoa até o nível baixo
