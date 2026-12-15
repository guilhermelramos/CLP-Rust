EQ(PHASE, 0) P(START) NO(A_IN) NO(B_IN) MOVE(1, PHASE) // Início na posição recolhida
EQ(PHASE, 1) NO(A_OUT) MOVE(2, PHASE) // A avançou
EQ(PHASE, 2) NO(B_OUT) MOVE(3, PHASE) // B avançou
EQ(PHASE, 3) NO(A_IN) MOVE(4, PHASE) // A recuou
EQ(PHASE, 4) NO(B_IN) MOVE(0, PHASE) // B recuou
{ EQ(PHASE, 1) | EQ(PHASE, 2) } COIL(EXTEND_A) // A+
{ EQ(PHASE, 2) | EQ(PHASE, 3) } COIL(EXTEND_B) // B+
