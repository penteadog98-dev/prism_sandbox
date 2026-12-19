# Scripts Luau

Este diretório conterá a lógica de jogo executada pelo runtime Prism.

- Cada módulo usa Luau padrão e retorna uma tabela.
- Módulos não acessam Bevy, Avian3D ou ECS diretamente.
- Dependências serão injetadas pelo bootstrap/loader; não pressupor `script.Parent` ou APIs Roblox.
- Chamadas ao motor usam API Prism tipada, validada no lado Rust.
- Não duplicar regras de jogo em Rust para contornar uma API Luau ainda ausente.

Domínio terrain:
- generation: seed, altura, estruturas e geração procedural.
- geometry: Cells A/B, orientações, faces e posicionamento Prism.
- composition: blocos, rampas, paredes, pisos e tetos.
- chunks: coordenadas, vizinhança, ativação e atualizações.
- validation: ocupação, limites e consistência.

Os módulos iniciais são esqueletos documentados. A implementação será incremental e testada.
