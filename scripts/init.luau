-- Entrada da lógica de jogo Prism.
-- O host Rust executa este módulo depois de registrar a API `prism`.

-- Luau -> Rust: mensagem simples.
prism.log("init.luau carregado")

-- Rust <- Luau: valor retornado pelo módulo.
return {
    version = "0.1.0",
}