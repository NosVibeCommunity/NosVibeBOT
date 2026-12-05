//! Chores of the repository, run with `cargo xtask <command>`:
//!
//! * `plugin new <id> [--tab | --page | --background]` starts a plugin from one of the
//!   templates (`plugins/_template-*`): a tab of every character's page (the default), a
//!   page of its own, or something that runs in the background with a settings panel.
//! * `plugin remove <id>` deletes a plugin and takes it out of the registry. Deleting the
//!   folder by hand leaves a registry that names it, and Cargo then builds nothing, this
//!   tool included.
//! * `plugin check` says whether every plugin can be built into NosVibeBOT: its manifest
//!   reads, its crate is named after its folder, and the registry lists it.
//! * `sync-plugins [--check]` writes `plugins/registry` from the folders of `plugins/`;
//!   with `--check` it only says whether it is what they give.

#![forbid(unsafe_code)]

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};

use anyhow::{Context, Result, bail, ensure};
use nosvibebot_plugin_api::{Manifest, is_id};

/// What the folders a new plugin is copied from begin with. They are plugins like the
/// others, which are compiled and tested, but not built into NosVibeBOT.
const TEMPLATE: &str = "_template-";
/// The templates, by the flag of `plugin new` that picks one. The first is the default.
const SHAPES: &[&str] = &["tab", "page", "background"];
const REGISTRY: &str = "registry";
/// Where the plugin API is, seen from the folder of a plugin.
const API_PATH: &str = "../../crates/plugin-api";
const WRITTEN_BY: &str = "Written by `cargo xtask sync-plugins` from the folders of plugins/: do not edit.";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let done = match args.as_slice() {
        ["sync-plugins"] => sync_plugins(false),
        ["sync-plugins", "--check"] => sync_plugins(true),
        ["plugin", "new", id] => new_plugin(id, SHAPES[0]),
        ["plugin", "new", id, shape] | ["plugin", "new", shape, id] if shape.starts_with("--") => new_plugin(id, &shape[2..]),
        ["plugin", "remove", id] => remove_plugin(id),
        ["plugin", "check"] => check_plugins(),
        _ => Err(anyhow::anyhow!(
            "usage: cargo xtask plugin new <id> [--tab | --page | --background] | plugin remove <id> | plugin check | sync-plugins [--check]"
        )),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::FAILURE
        }
    }
}

/// The root of the repository: where this crate's folder is.
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("xtask is a folder of the repository").to_owned()
}

/// The folders of `plugins/` that hold a plugin, by name, in order. The templates are
/// among them only when asked for.
fn plugin_folders(with_templates: bool) -> Result<Vec<String>> {
    let plugins = root().join("plugins");
    let mut folders = Vec::new();
    for entry in fs::read_dir(&plugins).with_context(|| format!("cannot read {}", plugins.display()))? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let template = name.starts_with(TEMPLATE);
        if !entry.file_type()?.is_dir() || name == REGISTRY || (template && !with_templates) {
            continue;
        }
        ensure!(template || is_id(&name), "plugins/{name} is not named like a plugin: small letters, digits and dashes");
        folders.push(name);
    }
    folders.sort();
    Ok(folders)
}

/// The id of the plugin in a folder: its name, without the `_` of a template.
fn id_of(folder: &str) -> &str {
    folder.strip_prefix('_').unwrap_or(folder)
}

/// The name of a plugin's crate, and how Rust spells it.
fn crate_of(id: &str) -> (String, String) {
    let name = format!("nosvibebot-plugin-{id}");
    let spelled = name.replace('-', "_");
    (name, spelled)
}

/// What `plugins/registry` holds for these plugins: its `Cargo.toml` and its `src/lib.rs`.
fn registry_of(ids: &[String]) -> (String, String) {
    let dependencies: String = ids.iter().map(|id| format!("{} = {{ path = \"../{id}\" }}\n", crate_of(id).0)).collect();
    let cargo = format!(
        "# {WRITTEN_BY}\n[package]\nname = \"nosvibebot-plugin-registry\"\ndescription = \"Every plugin compiled into NosVibeBOT.\"\n\
         version.workspace = true\nedition = \"2024\"\nlicense.workspace = true\n\n[dependencies]\n\
         nosvibebot-plugin-api = {{ path = \"../../crates/plugin-api\" }}\n{dependencies}"
    );
    let entries: String = ids
        .iter()
        .map(|id| format!("        Registered::new(\"{id}\", include_str!(\"../../{id}/plugin.toml\"), {}::plugin),\n", crate_of(id).1))
        .collect();
    let listed = ids.iter().map(|id| format!("\"{id}\"")).collect::<Vec<_>>().join(", ");
    // An empty list has no type of its own to compare with.
    let expected = if ids.is_empty() { "[\"\"; 0]".to_owned() } else { format!("[{listed}]") };
    let lib = format!(
        "//! Every plugin compiled into NosVibeBOT, in the order of their ids.\n//!\n//! {WRITTEN_BY}\n\n#![forbid(unsafe_code)]\n\n\
         use nosvibebot_plugin_api::Registered;\n\n/// The plugins, each with the id of its folder and its `plugin.toml`.\n\
         // Laid out by `cargo xtask sync-plugins`, whose check compares it to what it writes.\n#[rustfmt::skip]\n\
         pub fn all() -> Vec<Registered> {{\n    vec![\n{entries}    ]\n}}\n\n#[cfg(test)]\nmod tests {{\n    #[test]\n    \
         fn every_plugin_has_a_manifest_of_its_own() {{\n        \
         let ids: Vec<String> = super::all().into_iter().map(|plugin| plugin.manifest.id).collect();\n        \
         assert_eq!(ids, {expected});\n    }}\n}}\n"
    );
    (cargo, lib)
}

fn sync_plugins(check: bool) -> Result<()> {
    let ids = plugin_folders(false)?;
    let registry = root().join("plugins").join(REGISTRY);
    let (cargo, lib) = registry_of(&ids);
    let files = [(registry.join("Cargo.toml"), cargo), (registry.join("src").join("lib.rs"), lib)];
    if check {
        for (file, wanted) in &files {
            // The line endings are git's to choose.
            let have = fs::read_to_string(file).unwrap_or_default().replace("\r\n", "\n");
            ensure!(have == *wanted, "{} is not what the folders of plugins/ give: run `cargo xtask sync-plugins`", file.display());
        }
        println!("plugins/registry is up to date ({} plugins).", ids.len());
        return Ok(());
    }
    for (file, wanted) in &files {
        fs::create_dir_all(file.parent().expect("a file is in a folder"))?;
        fs::write(file, wanted).with_context(|| format!("cannot write {}", file.display()))?;
    }
    println!("Wrote plugins/registry for {} plugins: {}.", ids.len(), ids.join(", "));
    Ok(())
}

fn remove_plugin(id: &str) -> Result<()> {
    ensure!(is_id(id), "`{id}` is not the id of a plugin");
    let folder = root().join("plugins").join(id);
    ensure!(folder.join("plugin.toml").is_file(), "plugins/{id} is not a plugin");
    fs::remove_dir_all(&folder).with_context(|| format!("cannot delete {}", folder.display()))?;
    sync_plugins(false)?;
    println!("plugins/{id} is gone. What it kept for the player stays in the data folder.");
    Ok(())
}

fn new_plugin(id: &str, shape: &str) -> Result<()> {
    ensure!(SHAPES.contains(&shape), "`--{shape}` is not a kind of plugin: --tab, --page or --background");
    ensure!(is_id(id), "`{id}` cannot be the id of a plugin: small letters, digits and dashes, starting with a letter");
    // Their crates are there already, under these names.
    ensure!(!id.starts_with("template") && id != REGISTRY && id != "api", "`{id}` is not free: a crate of NosVibeBOT goes by it already");
    let plugins = root().join("plugins");
    let folder = plugins.join(id);
    ensure!(!folder.exists(), "plugins/{id} is there already");
    let template = format!("{TEMPLATE}{shape}");
    let name = {
        let mut words = id.replace('-', " ");
        words[..1].make_ascii_uppercase();
        words
    };
    let authors = authors_line(author().as_deref())?;
    let template_crate = crate_of(id_of(&template)).0;
    copy(&plugins.join(&template), &folder, &|text| {
        let text = text.replace(&template_crate, &crate_of(id).0).replace("authors = [\"@you\"]", &authors);
        // The first line of plugin.toml, and the title of README.md.
        text.replacen(&format!("name = \"Template: {shape}\""), &format!("name = \"{name}\""), 1).replacen(
            &format!("# Template: {shape}"),
            &format!("# {name}"),
            1,
        )
    })?;
    sync_plugins(false)?;
    println!(
        "plugins/{id} is a plugin now, built into NosVibeBOT. Say what it does in its plugin.toml, then run the app (`pnpm dev`): \
         it is on, and listed under Plugins."
    );
    Ok(())
}

/// Who makes the new plugin, as git knows them: a handle (`@name`), or a name of several words.
fn author() -> Option<String> {
    let output = Command::new("git").args(["config", "user.name"]).current_dir(root()).output().ok()?;
    let name = String::from_utf8(output.stdout).ok()?.trim().to_owned();
    match name.as_str() {
        "" => None,
        _ if name.contains(char::is_whitespace) => Some(name),
        _ => Some(format!("@{name}")),
    }
}

/// The `authors` line of a new plugin's `plugin.toml`. Written by the TOML library, so that
/// a name with quotes or backslashes (`CORP\Sam`) is a string TOML reads back as it was.
fn authors_line(author: Option<&str>) -> Result<String> {
    let authors: Vec<toml::Value> = author.map(|author| toml::Value::String(author.to_owned())).into_iter().collect();
    let table = toml::Table::from_iter([("authors".to_owned(), toml::Value::Array(authors))]);
    Ok(toml::to_string(&table)?.trim_end().to_owned())
}

/// Copies a folder, with what is text in it changed by `change`.
fn copy(from: &Path, to: &Path, change: &dyn Fn(&str) -> String) -> Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy(&entry.path(), &target, change)?;
        } else {
            match fs::read_to_string(entry.path()) {
                Ok(text) => fs::write(&target, change(&text))?,
                Err(_) => drop(fs::copy(entry.path(), &target)?),
            }
        }
    }
    Ok(())
}

fn check_plugins() -> Result<()> {
    let folders = plugin_folders(true)?;
    let mut problems = Vec::new();
    for folder in &folders {
        if let Err(e) = check_plugin(folder) {
            problems.push(format!("plugins/{folder}: {e:#}"));
        }
    }
    if let Err(e) = sync_plugins(true) {
        problems.push(format!("{e:#}"));
    }
    if problems.is_empty() {
        println!("{} plugins and templates can be built into NosVibeBOT.", folders.len());
        return Ok(());
    }
    bail!("{}", problems.join("\n       "))
}

/// Fails with what keeps a plugin from being built into NosVibeBOT.
fn check_plugin(folder: &str) -> Result<()> {
    let path = root().join("plugins").join(folder);
    let read = |file: &str| fs::read_to_string(path.join(file)).with_context(|| format!("it has no {file}"));
    let id = id_of(folder);

    Manifest::parse(id, &read("plugin.toml")?)?;
    let cargo: toml::Table = toml::from_str(&read("Cargo.toml")?).context("Cargo.toml")?;
    let named = cargo.get("package").and_then(|package| package.get("name")).and_then(toml::Value::as_str).unwrap_or_default();
    // The registry names it so.
    ensure!(named == crate_of(id).0, "Cargo.toml: the crate is `{named}`, not `{}`", crate_of(id).0);
    ensure!(path.join("src").join("lib.rs").is_file(), "it has no src/lib.rs with `pub fn plugin() -> impl Plugin`");
    // The window finds what a plugin shows there.
    if path.join("ui").is_dir() {
        ensure!(path.join("ui").join("index.tsx").is_file(), "it has a ui/ folder, but no ui/index.tsx");
    }
    let api = cargo.get("dependencies").and_then(|dependencies| dependencies.get("nosvibebot-plugin-api"));
    let path_of_api = api.and_then(|api| api.get("path")).and_then(toml::Value::as_str);
    ensure!(path_of_api == Some(API_PATH), "Cargo.toml: a plugin depends on `nosvibebot-plugin-api = {{ path = \"{API_PATH}\" }}`");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_registry_lists_the_plugins_in_order() {
        let (cargo, lib) = registry_of(&["a-b".to_owned(), "c".to_owned()]);
        assert!(cargo.contains("nosvibebot-plugin-a-b = { path = \"../a-b\" }\nnosvibebot-plugin-c = { path = \"../c\" }\n"));
        assert!(lib.contains("Registered::new(\"a-b\", include_str!(\"../../a-b/plugin.toml\"), nosvibebot_plugin_a_b::plugin),"));
        assert!(lib.contains("assert_eq!(ids, [\"a-b\", \"c\"]);"));
    }

    #[test]
    fn the_id_of_a_template_is_its_folder_without_the_underscore() {
        assert_eq!(id_of("_template-tab"), "template-tab");
        assert_eq!(id_of("log-viewer"), "log-viewer");
        for shape in SHAPES {
            assert!(root().join("plugins").join(format!("{TEMPLATE}{shape}")).join("plugin.toml").is_file(), "{shape}");
        }
    }

    #[test]
    fn any_git_name_makes_a_manifest_that_reads_back() {
        let template = fs::read_to_string(root().join("plugins").join(format!("{TEMPLATE}tab")).join("plugin.toml")).unwrap();
        for author in [Some("@Velosand"), Some("CORP\\Sam"), Some("Sam \"the man\" O'Neil"), Some("a\nb\\"), None] {
            let manifest = template.replace("authors = [\"@you\"]", &authors_line(author).unwrap());
            let read = Manifest::parse("p", &manifest).unwrap_or_else(|e| panic!("{author:?}: {e:#}"));
            assert_eq!(read.authors, author.into_iter().collect::<Vec<_>>());
        }
    }

    #[test]
    fn the_registry_in_the_repository_is_what_its_plugins_give() {
        sync_plugins(true).unwrap();
    }

    #[test]
    fn the_plugins_in_the_repository_can_be_built_in() {
        check_plugins().unwrap();
    }
}
