NO(ESTOP) NC(THERMAL) COIL(SAFE) // Cadeia de segurança: emergência solta e sem sobrecarga
{ NO(START) | NO(AUTO_RUN) } NO(SEL_AUTO) NC(STOP) NO(SAFE) COIL(AUTO_RUN) // Automático: partida com selo
NO(START) NO(SEL_MANUAL) NC(STOP) NO(SAFE) COIL(JOG) // Manual: o motor só gira com o botão pressionado
{ NO(AUTO_RUN) | NO(JOG) } COIL(KM) // Contator principal
NO(RUNNING) COIL(LAMP_RUN) // Sinaleiro verde
NO(SEL_MANUAL) COIL(LAMP_MANUAL) // Sinaleiro âmbar
{ NC(ESTOP) | NO(THERMAL) } COIL(LAMP_FAULT) // Sinaleiro vermelho
NC(ESTOP) NO($CLK2) COIL(HORN) // Buzina intermitente na emergência
