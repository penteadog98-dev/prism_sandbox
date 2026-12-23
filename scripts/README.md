# Scripts Luau

Este diretório contém a lógica de jogo executada pelo runtime Prism.

- Cada módulo usa Luau padrão e retorna uma tabela.
- Módulos não acessam Bevy, Avian3D ou ECS diretamente.
- Dependências são carregadas pelo bootstrap/loader; não pressupor `script.Parent` ou APIs Roblox.
- Chamadas ao motor usam a API Prism tipada, validada no lado Rust.
- Não duplicar regras de jogo em Rust para contornar uma API Luau ainda ausente.

## Terreno

A pasta `terrain/geometry` contém os módulos geométricos ativos: Prism, Cells A/B, rotações, faces e posicionamento.

Os módulos de Chunks, composição, geração e validação serão adicionados quando suas implementações começarem. Não manter arquivos vazios ou esqueletos separados apenas para reservar nomes; cada novo módulo deve corresponder a uma responsabilidade implementada e necessária.
