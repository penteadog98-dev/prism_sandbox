//! Runtime de scripts Luau do Prism Sandbox.
//!
//! Rust mantém a infraestrutura do motor; as regras do jogo serão carregadas
//! por scripts Luau através de APIs explícitas.

use bevy::prelude::*;

#[cfg(not(target_arch = "wasm32"))]
use std::sync::Mutex;

#[cfg(not(target_arch = "wasm32"))]
use mlua::Lua;

/// Inicializa o ambiente de scripting no início da aplicação.
pub struct ScriptingPlugin;

#[cfg(not(target_arch = "wasm32"))]
#[derive(Resource)]
pub struct LuauRuntime {
    // Mutex permite armazenar o estado Lua como recurso Send + Sync do Bevy.
    lua: Mutex<Lua>,
}

impl Plugin for ScriptingPlugin {
    fn build(&self, app: &mut App) {
        #[cfg(not(target_arch = "wasm32"))]
        app.add_systems(Startup, initialize_luau);

        #[cfg(target_arch = "wasm32")]
        app.add_systems(Startup, report_wasm_runtime_pending);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn initialize_luau(mut commands: Commands) {
    let lua = Lua::new();

    // Bootstrap mínimo: confirma que a VM executa código Luau.
    let result = lua
        .load("PRISM_RUNTIME_VERSION = '0.1.0'")
        .set_name("prism/bootstrap")
        .exec();

    match result {
        Ok(()) => {
            info!("Runtime Luau inicializado.");
            commands.insert_resource(LuauRuntime {
                lua: Mutex::new(lua),
            });
        }
        Err(error) => {
            error!("Falha ao inicializar o runtime Luau: {error}");
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn report_wasm_runtime_pending() {
    warn!(
        "Runtime Luau ainda não está habilitado para WASM;          a integração será validada em uma etapa específica."
    );
}

#[cfg(test)]
mod tests {
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn luau_vm_executes_a_script() {
        let lua = mlua::Lua::new();
        let value = lua
            .load("return 6 * 7")
            .eval::<i64>()
            .expect("Luau deve executar uma expressão simples");

        assert_eq!(value, 42);
    }
}
