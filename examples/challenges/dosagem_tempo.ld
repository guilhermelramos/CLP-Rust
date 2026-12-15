{ NO(START) | NO(BUSY) } NO(STOP) NC(T0) NC(T1) NC(T2) COIL(BUSY) // Dosagem em andamento
NO(BUSY) NO(DOSE_1) TON(T0, T#2s) // Posição 1: 2 s
NO(BUSY) NO(DOSE_2) TON(T1, T#4s) // Posição 2: 4 s
NO(BUSY) NO(DOSE_3) TON(T2, T#6s) // Posição 3: 6 s
NO(BUSY) COIL(PUMP) // Bomba acompanha a dosagem
