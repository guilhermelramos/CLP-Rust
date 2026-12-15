{ NO(HIGH) | NO(DEMAND) } NO(LOW) COIL(DEMAND) // Esvazia do nível alto até o nível baixo
N(DEMAND) NC(LEAD2) COIL(NEXT) // Ao fim de cada ciclo, a outra bomba passa a ser a principal
N(DEMAND) NO(LEAD2) RESET(LEAD2) // Volta para a bomba 1
NO(NEXT) SET(LEAD2) // Passa para a bomba 2 (o primeiro ciclo é da bomba 1)
NO(PUMP1) NC(RUN1) TON(T0, T#2s) SET(FAIL1) // Bomba 1 ligada sem vazão por 2 s: falha
NO(PUMP2) NC(RUN2) TON(T1, T#2s) SET(FAIL2) // Bomba 2 ligada sem vazão por 2 s: falha
NO(ACK) RESET(FAIL1) // Reconhece a falha da bomba 1
NO(ACK) RESET(FAIL2) // Reconhece a falha da bomba 2
NO(DEMAND) { NC(LEAD2) NC(FAIL1) | NO(LEAD2) NO(FAIL2) } COIL(PUMP1) // Bomba 1: principal ou reserva
NO(DEMAND) { NO(LEAD2) NC(FAIL2) | NC(LEAD2) NO(FAIL1) } COIL(PUMP2) // Bomba 2: principal ou reserva
{ NO(FAIL1) | NO(FAIL2) } COIL(ALARM) // Alarme enquanto houver falha
