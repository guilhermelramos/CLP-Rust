{ NO(START) | NO(AUTO) } NC(STOP) COIL(AUTO) // Habilitação geral
NO(AUTO) NC(VALVE) NC(HIGH) COIL(PUMP) // Enche até o nível alto, a menos que esteja esvaziando
NO(AUTO) { NO(HIGH) | NO(VALVE) } NC(LOW) COIL(VALVE) // Esvazia do nível alto até o nível baixo
