NO(ENTRY_LOOP) CTUD(C0, 4, EXIT_LOOP) // Vagas ocupadas: sobe na entrada e desce na saída
NO(C0) COIL(FULL_SIGN) // Placa de lotado com todas as vagas ocupadas
{ NO(ENTRY_WAIT) NC(C0) | NO(ENTRY_LOOP) } COIL(ENTRY_ARM) // Cancela de entrada só com vaga livre
{ NO(EXIT_WAIT) | NO(EXIT_LOOP) } COIL(EXIT_ARM) // Cancela de saída
