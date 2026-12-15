{ NO(START) | NO(AUTO) } NC(STOP) COIL(AUTO) // Habilitação geral
NO(AUTO) COIL(VALVE) // Consumo contínuo
NO(AUTO) PID(65.0, LEVEL, 5.0, 0.8, 0.1, TRUE, 0.0, SPEED) // Controle proporcional, integral e derivativo
