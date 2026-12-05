//! The Luau a macro runs in, and the walls around it.
//!
//! NosVibeBOT runs as administrator and macros may come from other players' `.yaml` files, so a macro gets
//! nothing but the language and the API of [`super::api`]: no files, no processes, no
//! network, no loading of other code and never precompiled bytecode (which is how Lua
//! sandboxes are usually broken out of). Its memory is limited, and a macro that computes
//! for long without ever waiting is ended.

use std::{sync::Arc, time::Duration};

use mlua::{Error as LuaError, Function, Lua, LuaOptions, Result as LuaResult, StdLib, Value, VmState, chunk::ChunkMode};

use super::ctx::Guard;

/// How much memory one macro may use.
const MEMORY_LIMIT: usize = 32 * 1024 * 1024;
/// How long a macro may compute without waiting for anything.
pub const BUSY_LIMIT: Duration = Duration::from_secs(3);
/// What scripts are called in messages: errors read `macro:12: ...`.
pub const CHUNK_NAME: &str = "=macro";

/// The libraries of the language a macro may use. Luau's `os` only tells the time.
fn libraries() -> StdLib {
    StdLib::COROUTINE | StdLib::TABLE | StdLib::STRING | StdLib::UTF8 | StdLib::BIT | StdLib::MATH | StdLib::BUFFER | StdLib::OS
}

/// What the base library has that a macro must not have: ways to load code, and to reach
/// into the environments of other functions.
const REMOVED: [&str; 10] =
    ["loadstring", "load", "dofile", "loadfile", "require", "getfenv", "setfenv", "collectgarbage", "newproxy", "gcinfo"];

/// A fresh Luau state for one macro, or for the checks of the triggers of one client.
/// `install` puts the API in; after it, the globals cannot be changed (each script gets an
/// environment of its own on top of them).
pub fn new_vm(guard: Arc<Guard>, install: impl FnOnce(&Lua) -> LuaResult<()>) -> LuaResult<Lua> {
    let lua = Lua::new_with(libraries(), LuaOptions::new())?;
    lua.set_memory_limit(MEMORY_LIMIT)?;
    let globals = lua.globals();
    for name in REMOVED {
        globals.raw_set(name, Value::Nil)?;
    }
    install(&lua)?;
    lua.sandbox(true)?;
    lua.set_interrupt(move |_| {
        if guard.stopped() {
            return Err(LuaError::runtime("the macro was stopped"));
        }
        if guard.busy_for() > BUSY_LIMIT {
            return Err(LuaError::runtime(format!(
                "the macro computed for {} seconds without waiting: put a wait() into its loops",
                BUSY_LIMIT.as_secs()
            )));
        }
        Ok(VmState::Continue)
    });
    Ok(lua)
}

/// Compiles a script, from source text only.
pub fn compile(lua: &Lua, source: &str) -> LuaResult<Function> {
    lua.load(source).set_name(CHUNK_NAME).set_mode(ChunkMode::Text).into_function()
}

/// A message about an error for a person.
pub fn describe(error: &LuaError) -> String {
    let message = match error {
        LuaError::CallbackError { cause, .. } => innermost(cause).to_string(),
        LuaError::SyntaxError { message, .. } | LuaError::RuntimeError(message) => message.clone(),
        other => other.to_string(),
    };
    // Lua adds a traceback to some messages, which says nothing to a player.
    let message = message.split("\nstack traceback:").next().unwrap_or_default();
    strip_location(message).trim().to_owned()
}

fn innermost(error: &LuaError) -> &LuaError {
    match error {
        LuaError::CallbackError { cause, .. } | LuaError::WithContext { cause, .. } => innermost(cause),
        other => other,
    }
}

/// A message without the `macro:12: ` it starts with, and without Lua's "runtime error: ".
fn strip_location(message: &str) -> &str {
    let message = message.strip_prefix("runtime error: ").unwrap_or(message);
    match message.strip_prefix("macro:") {
        Some(rest) => {
            let digits = rest.chars().take_while(char::is_ascii_digit).count();
            rest[digits..].strip_prefix(": ").unwrap_or(message)
        }
        None => message,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vm() -> Lua {
        new_vm(Guard::new(), |_| Ok(())).unwrap()
    }

    #[test]
    fn nothing_to_load_code_or_reach_the_system() {
        let lua = vm();
        for name in REMOVED.iter().chain(&["io", "package", "debug", "ffi", "jit"]) {
            let value: Value = lua.load(format!("return {name}")).eval().unwrap();
            assert!(value.is_nil(), "{name} is reachable");
        }
        let os: Vec<String> =
            lua.load("local names = {} for name in pairs(os) do table.insert(names, name) end return names").eval().unwrap();
        assert!(os.iter().all(|name| ["clock", "date", "difftime", "time"].contains(&name.as_str())), "{os:?}");
    }

    #[test]
    fn bytecode_is_refused() {
        let lua = vm();
        let bytecode = mlua::chunk::Compiler::new().compile("return 1").unwrap();
        assert!(lua.load(&bytecode[..]).set_mode(ChunkMode::Text).exec().is_err());
        assert!(compile(&lua, std::str::from_utf8(&bytecode).unwrap_or("\u{1b}Lua")).is_err());
    }

    #[test]
    fn globals_of_the_api_cannot_be_replaced() {
        let lua = new_vm(Guard::new(), |lua| lua.globals().set("player", lua.create_table()?)).unwrap();
        // A script may make globals of its own, which shadow but never change the API's.
        lua.load("x = 1").exec().unwrap();
        assert!(lua.load("player.walk_to = nil").exec().is_err());
        assert!(lua.load("string.rep = nil").exec().is_err());
    }

    #[test]
    fn memory_is_limited() {
        let error = vm().load("local t = {} for i = 1, 1e8 do t[i] = string.rep('x', 1000) .. i end").exec().unwrap_err();
        assert!(matches!(error, LuaError::MemoryError(_)) || error.to_string().contains("memory"), "{error}");
    }

    #[test]
    fn busy_loops_are_ended() {
        let started = std::time::Instant::now();
        let error = vm().load("while true do end").exec().unwrap_err();
        assert!(error.to_string().contains("without waiting"), "{error}");
        assert!(started.elapsed() < BUSY_LIMIT * 2);
    }

    #[test]
    fn a_stopped_macro_ends() {
        let guard = Guard::new();
        let lua = new_vm(guard.clone(), |_| Ok(())).unwrap();
        guard.stop();
        assert!(lua.load("while true do end").exec().unwrap_err().to_string().contains("stopped"));
    }

    #[test]
    fn errors_are_told_without_their_place() {
        let lua = vm();
        let error = compile(&lua, "local a = 1\n\nerror('boom')").unwrap().call::<()>(()).unwrap_err();
        assert_eq!(describe(&error), "boom");
    }
}
