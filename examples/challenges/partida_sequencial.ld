{ NO(START) | NO(MOTOR_A) } NO(STOP) COIL(MOTOR_A) // Motor A com selo
NO(MOTOR_A) TON(T0, T#3s) // Espera até o motor B
NO(T0) COIL(MOTOR_B) // Motor B
NO(T0) TON(T1, T#3s) // Espera até o motor C
NO(T1) COIL(MOTOR_C) // Motor C
