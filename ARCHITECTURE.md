# Prism Sandbox — arquitetura

## Separação de responsabilidades

- **Rust:** Bevy/ECS, renderização, GPU, física, colliders, entrada, memória, armazenamento e serviços nativos.
- **Luau:** regras do terreno, geometria Prism, composição, geração procedural, lógica de Chunks, construção, interação, criaturas, interface e mods.
- **Ponte:** API Prism tipada e controlada. Scripts não recebem acesso irrestrito a World, Commands ou recursos internos. Luau solicita operações; Rust valida e materializa malhas, materiais e colisores.

## Estado da migração

Os módulos Rust atuais foram preservados. `main.rs` ainda contém lógica legada de mundo, malha e colisores; portanto, a migração para a nova arquitetura ainda não está concluída.

- `src/prism.rs`: geometria Prism e colisão existentes, mantidas como referência.
- `src/terrain.rs`: gerador legado/provisório e testes geométricos.
- `src/chunks.rs`: esqueleto da infraestrutura de Chunks.
- `src/scripting.rs`: inicialização experimental do runtime Luau.
- `src/player.rs` e `src/player_ui.rs`: implementação atual do jogador e interface em Rust.

A redução de `main.rs` e a migração de regras para Luau serão incrementais, preservando comportamento e testes.

## Estrutura Luau

`scripts/init.luau` é a entrada da lógica de jogo. `scripts/terrain/init.luau` é a entrada do domínio de terreno. Atualmente, `scripts/terrain/geometry/` contém os módulos geométricos ativos: Prism, Cells, faces, rotações e posicionamento.

Chunks, composição, geração e validação serão organizadas em módulos quando suas implementações forem iniciadas. Não criar antecipadamente vários arquivos vazios para cada conceito; separar módulos quando houver responsabilidades e dependências reais que justifiquem a divisão.

Cada módulo retorna uma tabela Luau; dependências serão carregadas pelo loader Rust–Luau, sem pressupor APIs Roblox.

## Invariantes preservados

- Block = 16×16×16 unidades internas; 1 Block = 1 metro.
- Cell = metade volumétrica; Cells A/B complementares formam Block sem lacuna ou sobreposição.
- Coordenadas inteiras. Conversões de formatos legados para A/B somente por equivalência geométrica exata.
- Hipotenusa orientada para a Cell complementar, com normal exterior coerente.
- Chunk = 8×8 Cells na horizontal, com seções Y=-80..0 e Y=0..+80 ativadas em conjunto.
- Duas malhas visuais por Chunk e uma malha de colisão por Chunk cobrindo ambas as seções.
- Geração determinística, sob demanda e incremental. Chunk não gerada é desconhecida, não vazia.
- Alterações de fronteira invalidam também as Chunks vizinhas.

## Limites desta etapa

Esta organização mantém os módulos geométricos existentes e remove apenas esqueletos vazios ainda não utilizados. Não implementa loader, API Rust–Luau, migração das regras ou runtime WASM. Os domínios restantes serão implementados incrementalmente, sem reservar arquivos prematuramente.
