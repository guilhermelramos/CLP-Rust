{ GT(TEMP, 6.0) | NO(COOL) } GT(TEMP, 2.0) COIL(COOL) // Pede frio entre 2 e 6 °C
NO(ICE) COIL(DEFROST) // Degelo enquanto houver gelo na serpentina
NC(COMP) TON(T1, T#5s) // Tempo mínimo desligado do compressor
NO(COOL) NC(DEFROST) { NO(T1) | NO(COMP) } COIL(COMP) // Compressor com selo e sem degelo
NO(DEFROST) COIL(HEATER) // Resistência de degelo
GT(TEMP, 10.0) NC(DOOR) TON(T0, T#10s) COIL(ALARM) // Alarme de temperatura alta com porta fechada
