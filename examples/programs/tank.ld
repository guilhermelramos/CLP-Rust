{ NO(START) | NO(AUTO) } NC(STOP) COIL(AUTO) // Habilitação geral
NO(AUTO) NC(VALVE) NC(HIGH) COIL(PUMP) // Enche até o nível alto, a menos que esteja esvaziando
NO(AUTO) { NO(HIGH) | NO(VALVE) } NC(LOW) COIL(VALVE) // Esvazia do nível alto até o nível baixo
MOVE(LEVEL, LEVEL_METER) // Repete o nível no medidor analógico do painel
MOVE(0.0, SPEED) // Inversor parado: o liga-desliga usa só o contator da bomba
