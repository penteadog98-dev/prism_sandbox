//! Runtime de scripts Luau do Prism Sandbox.
//!
//! Rust mantém a infraestrutura do motor; as regras do jogo serão carregadas
//! por scripts Luau através de APIs explícitas.
//!
//! Etapa atual: apenas validar a conexão Rust <-> Luau.
//! - Rust inicializa a VM e executa `scripts/init.luau`.
//! - Rust recebe o valor retornado pelo script (tabela com `version`).
//! - Luau envia uma mensagem simples a Rust via `prism.log(texto)`.
//! - Erros de execução são devolvidos como `Err` e apenas registrados no log:
//!   nunca derrubam o jogo.

use bevy::prelude::*;

#[cfg(not(target_arch = "wasm32"))]
use std::sync::Mutex;

#[cfg(not(target_arch = "wasm32"))]
use mlua::{Lua, Table};

/// Script de entrada, embutido em tempo de compilação a partir de
/// `scripts/init.luau` (sem depender do diretório de trabalho em execução).
#[cfg(not(target_arch = "wasm32"))]
const INIT_SCRIPT: &str = include_str!("../scripts/init.luau");

/// Inicializa o ambiente de scripting no início da aplicação.
pub struct ScriptingPlugin;

#[cfg(not(target_arch = "wasm32"))]
#[derive(Resource)]
pub struct LuauRuntime {
    // Mutex permite armazenar o estado Lua como recurso Send + Sync do Bevy.
    lua: Mutex<Lua>,
}

/// Resultado de uma execução bem-sucedida de `init.luau`.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InitReport {
    /// Valor do campo `version` da tabela retornada pelo script.
    pub version: String,
}

impl Plugin for ScriptingPlugin {
    fn build(&self, app: &mut App) {
        #[cfg(not(target_arch = "wasm32"))]
        app.add_systems(Startup, initialize_luau);

        #[cfg(target_arch = "wasm32")]
        app.add_systems(Startup, report_wasm_runtime_pending);
    }
}

/// Registra a API mínima `prism` na VM.
///
/// - `prism.log(texto)`: Luau envia uma mensagem a Rust, que a entrega a
///   `on_message`. Argumento que não seja texto gera erro Luau (capturável).
#[cfg(not(target_arch = "wasm32"))]
pub fn install_prism_api(
    lua: &Lua,
    on_message: impl Fn(String) + Send + 'static,
) -> mlua::Result<()> {
    let prism = lua.create_table()?;
    prism.set(
        "log",
        lua.create_function(move |_, message: String| {
            on_message(message);
            Ok(())
        })?,
    )?;
    lua.globals().set("prism", prism)?;
    Ok(())
}

/// Executa o código-fonte de `init.luau` e lê o valor retornado.
///
/// Qualquer falha (sintaxe, erro em tempo de execução, retorno que não seja
/// uma tabela com `version` textual) volta como `Err`, sem panic.
#[cfg(not(target_arch = "wasm32"))]
pub fn run_init_script(lua: &Lua, source: &str) -> mlua::Result<InitReport> {
    let module: Table = lua.load(source).set_name("=prism/init").eval()?;
    let version: String = module.get("version")?;
    Ok(InitReport { version })
}

#[cfg(not(target_arch = "wasm32"))]
fn initialize_luau(mut commands: Commands) {
    let lua = Lua::new();

    // Bootstrap mínimo: confirma que a VM executa código Luau.
    let bootstrap = lua
        .load("PRISM_RUNTIME_VERSION = '0.1.0'")
        .set_name("prism/bootstrap")
        .exec();

    if let Err(error) = bootstrap {
        error!("Falha ao inicializar o runtime Luau: {error}");
        return;
    }
    info!("Runtime Luau inicializado.");

    if let Err(error) = install_prism_api(&lua, |message| info!("[luau] {message}")) {
        error!("Falha ao registrar a API Prism no Luau: {error}");
        return;
    }

    // Um erro em init.luau é apenas registrado: o jogo continua.
    match run_init_script(&lua, INIT_SCRIPT) {
        Ok(report) => info!(
            "scripts/init.luau executado; versão recebida: {}",
            report.version
        ),
        Err(error) => error!("Falha ao executar scripts/init.luau: {error}"),
    }

    commands.insert_resource(LuauRuntime {
        lua: Mutex::new(lua),
    });
}

#[cfg(target_arch = "wasm32")]
fn report_wasm_runtime_pending() {
    warn!(
        "Runtime Luau ainda não está habilitado para WASM; a integração será validada em uma etapa específica."
    );
}

#[cfg(test)]
mod tests {
    #[cfg(not(target_arch = "wasm32"))]
    use super::*;
    #[cfg(not(target_arch = "wasm32"))]
    use std::sync::{Arc, Mutex};

    #[cfg(not(target_arch = "wasm32"))]
    fn lua_with_sink() -> (Lua, Arc<Mutex<Vec<String>>>) {
        let lua = Lua::new();
        let sink = Arc::new(Mutex::new(Vec::new()));
        let sink_for_lua = Arc::clone(&sink);
        install_prism_api(&lua, move |message| {
            sink_for_lua.lock().unwrap().push(message);
        })
        .expect("a API Prism deve ser registrada");
        (lua, sink)
    }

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

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn init_script_returns_value_and_sends_message() {
        let (lua, sink) = lua_with_sink();

        let report = run_init_script(&lua, INIT_SCRIPT).expect("init.luau deve executar");

        // Rust recebeu o valor retornado pelo script.
        assert_eq!(report.version, "0.1.0");
        // Luau enviou uma mensagem a Rust.
        assert_eq!(*sink.lock().unwrap(), vec!["init.luau carregado".to_string()]);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn runtime_error_is_returned_and_vm_stays_usable() {
        let (lua, _sink) = lua_with_sink();

        let error = run_init_script(&lua, "error('falha de teste')")
            .expect_err("erro de execução deve virar Err");
        assert!(error.to_string().contains("falha de teste"));

        // A VM continua utilizável depois do erro.
        let value = lua.load("return 1 + 1").eval::<i64>().unwrap();
        assert_eq!(value, 2);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn syntax_error_is_returned() {
        let (lua, _sink) = lua_with_sink();
        assert!(run_init_script(&lua, "return {").is_err());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn invalid_api_call_is_returned_as_error() {
        let (lua, sink) = lua_with_sink();

        // prism.log exige texto; nil gera erro capturável, sem panic.
        let result = run_init_script(&lua, "prism.log(nil) return { version = 'x' }");

        assert!(result.is_err());
        assert!(sink.lock().unwrap().is_empty());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn invalid_return_value_is_returned_as_error() {
        let (lua, _sink) = lua_with_sink();

        assert!(run_init_script(&lua, "return 5").is_err());
        assert!(run_init_script(&lua, "return {}").is_err());
    }
}