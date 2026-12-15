P(ALARM_IN) SET(%MX0.0) // Alarme novo ainda não reconhecido
NO(ACK) RESET(%MX0.0) // ACK reconhece
NO(%MX0.0) COIL(HORN) // Buzina toca até o reconhecimento
{ NO(ALARM_IN) | NO(%MX0.0) } COIL(LAMP) // Lâmpada enquanto houver alarme ou pendência
