//! Gerenciamento espacial das Chunks (esqueleto da Etapa 1: ainda sem código).
//!
//! Responsabilidades previstas (especificação, seções 4 a 8):
//! - Chunk = coluna de 8 x 8 células, com duas seções verticais
//!   (Y = -80..0 e Y = 0..+80) que compartilham o mesmo estado de ativação.
//! - Ativação (raio de 2 Chunks), desativação (além de 3) e histerese.
//! - Geração progressiva, distribuída entre vários quadros.
//! - Consulta às Chunks vizinhas (vizinha não gerada = desconhecida).
//! - Sistema dirty e reconstrução seletiva das malhas.