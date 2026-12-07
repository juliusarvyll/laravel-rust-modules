use std::fs;
use std::path::{Path, PathBuf};

use laravel::console::Console;
use laravel::str::Str;

use crate::activator::Statuses;
use crate::config::ModulesConfig;

include!(concat!(env!("OUT_DIR"), "/stubs.rs"));

/// The line in the app's `Cargo.toml` after which `module:make` adds each module's dependency.
pub const DEPENDENCY_MARKER: &str = "# Modules (managed by `laravel module:make` and `module:delete`)\n";
/// The macro call in the registry file that lists each module's provider.
pub const REGISTRY_MACRO: &str = "laravel_rust_modules::modules!";
/// The line in a module's `lib.rs` after which generators wire extra registrations.
pub const REGISTER_MARKER: &str = "    fn register(&self, app: &mut Registrar) {\n";

/// A module as it exists on disk, which commands work with.
#[derive(Debug, Clone)]
pub struct Local {
    /// The StudlyCase name, such as `StudentAffairs`.
    pub name: String,
    pub root: PathBuf,
}

impl Local {
    pub fn named(name: &str, config: &ModulesConfig) -> Self {
        Self {
            name: name.studly(),
            root: PathBuf::from(&config.path),
        }
    }

    pub fn path(&self) -> PathBuf {
        self.root.join(&self.name)
    }

    pub fn join(&self, path: impl AsRef<Path>) -> PathBuf {
        self.path().join(path)
    }

    /// The crate name, such as `student_affairs`.
    pub fn crate_name(&self) -> String {
        self.name.snake()
    }

    pub fn lower_name(&self) -> String {
        self.name.to_lowercase()
    }

    /// The replacements every stub can use, named as in nwidart's stubs.
    pub fn replacements(&self) -> Vec<(&'static str, String)> {
        vec![
            ("STUDLY_NAME", self.name.clone()),
            ("LOWER_NAME", self.lower_name()),
            ("SNAKE_NAME", self.crate_name()),
            ("KEBAB_NAME", self.name.kebab()),
            ("PLURAL_LOWER_NAME", self.lower_name().plural()),
            ("CRATE_NAME", self.crate_name()),
        ]
    }
}

/// The modules that exist on disk, in name order.
pub fn installed(config: &ModulesConfig) -> laravel::Result<Vec<Local>> {
    let Ok(entries) = fs::read_dir(&config.path) else {
        return Ok(Vec::new());
    };

    let mut modules = Vec::new();
    for entry in entries {
        let path = entry?.path();
        if path.join("Cargo.toml").exists()
            && let Some(name) = path.file_name().and_then(|name| name.to_str())
        {
            modules.push(Local {
                name: name.to_owned(),
                root: PathBuf::from(&config.path),
            });
        }
    }
    modules.sort_by(|a, b| a.name.cmp(&b.name));

    Ok(modules)
}

/// Find the named module, or the one `module:use` chose when no name is given.
pub fn resolve(name: Option<&str>, config: &ModulesConfig, console: &mut Console) -> laravel::Result<Option<Local>> {
    let Some(name) = name.map(str::to_owned).or_else(|| used(config)) else {
        console.error("Name a module, or choose one first with `laravel module:use <Module>`.");
        return Ok(None);
    };

    let module = installed(config)?
        .into_iter()
        .find(|module| module.name.to_lowercase() == name.to_lowercase() || module.crate_name() == name.snake());

    if module.is_none() {
        console.error(format!("Module `{}` does not exist.", name.studly()));
    }

    Ok(module)
}

/// The named modules, or every module when none are named.
pub fn resolve_many(
    names: &[String],
    config: &ModulesConfig,
    console: &mut Console,
) -> laravel::Result<Option<Vec<Local>>> {
    if names.is_empty() {
        return Ok(Some(installed(config)?));
    }

    let mut modules = Vec::new();
    for name in names {
        match resolve(Some(name), config, console)? {
            Some(module) => modules.push(module),
            None => return Ok(None),
        }
    }

    Ok(Some(modules))
}

pub fn used(config: &ModulesConfig) -> Option<String> {
    fs::read_to_string(&config.used_file)
        .ok()
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
}

pub fn statuses(config: &ModulesConfig) -> Statuses {
    Statuses::read(&config.statuses_file)
}

/// A stub's contents: the project's published copy if there is one, otherwise the built-in one.
pub fn stub(name: &str, config: &ModulesConfig) -> String {
    let published = Path::new(&config.stubs_path).join(format!("{name}.stub"));
    if let Ok(contents) = fs::read_to_string(published) {
        return contents;
    }

    STUBS
        .iter()
        .find(|(stub, _)| *stub == name)
        .map(|(_, contents)| (*contents).to_owned())
        .unwrap_or_else(|| panic!("the `{name}` stub is missing"))
}

/// Replace each `$KEY$` in `text`.
pub fn fill(text: &str, replacements: &[(&str, String)]) -> String {
    replacements.iter().fold(text.to_owned(), |text, (key, value)| {
        text.replace(&format!("${key}$"), value)
    })
}

pub fn write(path: &Path, contents: &str) -> laravel::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, contents)?;
    Ok(())
}

/// Write a new file, refusing to overwrite one unless `force` is set.
pub fn create(path: &Path, contents: &str, force: bool, console: &mut Console) -> laravel::Result<bool> {
    if path.exists() && !force {
        console.error(format!("`{}` already exists.", path.display()));
        return Ok(false);
    }

    write(path, contents)?;
    console.success(format!("Created `{}`.", path.display()));
    Ok(true)
}

pub fn append(path: &Path, text: &str) -> laravel::Result<()> {
    let mut contents = fs::read_to_string(path).unwrap_or_default();
    if contents.contains(text) {
        return Ok(());
    }
    if !contents.is_empty() && !contents.ends_with('\n') {
        contents.push('\n');
    }
    contents.push_str(text);
    write(path, &contents)
}

pub fn insert_after(path: &Path, marker: &str, text: &str) -> laravel::Result<()> {
    let contents = fs::read_to_string(path)?;
    if contents.contains(text) {
        return Ok(());
    }
    let Some(index) = contents.find(marker) else {
        return Err(laravel::Error::msg(format!(
            "`{}` is missing the line `{}`.",
            path.display(),
            marker.trim_end()
        )));
    };

    let at = index + marker.len();
    fs::write(path, format!("{}{text}{}", &contents[..at], &contents[at..]))?;
    Ok(())
}

pub fn remove_lines(path: &Path, starting_with: &str) -> laravel::Result<()> {
    let contents = fs::read_to_string(path)?;
    let kept: String = contents
        .split_inclusive('\n')
        .filter(|line| !line.starts_with(starting_with))
        .collect();
    fs::write(path, kept)?;
    Ok(())
}

/// Declare `pub mod <name>;` in a module's `src/lib.rs`, keeping the declarations sorted.
pub fn declare_mod(lib: &Path, name: &str) -> laravel::Result<()> {
    let contents = fs::read_to_string(lib)?;
    let declaration = format!("pub mod {name};");
    if contents.lines().any(|line| line == declaration) {
        return Ok(());
    }

    let mut lines: Vec<&str> = contents.lines().collect();
    let first = lines
        .iter()
        .position(|line| line.starts_with("pub mod ") || line.starts_with("mod ") || line.starts_with("#[path"));
    let at = match first {
        None => 0,
        Some(first) => {
            let end = lines[first..]
                .iter()
                .position(|line| line.is_empty())
                .map_or(lines.len(), |offset| first + offset);
            (first..end)
                .find(|&index| {
                    let line = lines[index];
                    line.starts_with("#[path") || (line.starts_with("pub mod ") && line > declaration.as_str())
                })
                .unwrap_or(end)
        }
    };
    lines.insert(at, &declaration);

    let mut contents = lines.join("\n");
    contents.push('\n');
    fs::write(lib, contents)?;
    Ok(())
}

/// Make `src/<folder>/<file>.rs` reachable: declare the folder in `lib.rs`, and the file in the
/// folder's `mod.rs`, re-exporting its items when `reexport` is set.
pub fn wire_file(module: &Local, folder: &str, file: &str, reexport: bool) -> laravel::Result<()> {
    let mut parent = module.join("src");
    let mut parts = folder.split('/').peekable();
    let top = parts.next().unwrap_or(folder);
    declare_mod(&module.join("src/lib.rs"), top)?;
    parent.push(top);

    for part in parts {
        append(&parent.join("mod.rs"), &format!("pub mod {part};\n"))?;
        parent.push(part);
    }

    let declaration = if reexport {
        format!("pub mod {file};\npub use {file}::*;\n")
    } else {
        format!("mod {file};\n")
    };
    append(&parent.join("mod.rs"), &declaration)
}

/// Change the providers listed in the registry's `modules!` call, however rustfmt laid it out,
/// and write the list back one provider per line.
pub fn edit_registry(path: &Path, edit: impl FnOnce(&mut Vec<String>)) -> laravel::Result<()> {
    let contents = fs::read_to_string(path)?;
    let missing = || laravel::Error::msg(format!("`{}` has no `{REGISTRY_MACRO} {{ .. }}` call.", path.display()));

    let start = contents.find(REGISTRY_MACRO).ok_or_else(missing)?;
    let open = start + contents[start..].find('{').ok_or_else(missing)?;
    let close = open + contents[open..].find('}').ok_or_else(missing)?;

    let mut providers: Vec<String> = contents[open + 1..close]
        .split(',')
        .map(|provider| provider.split_whitespace().collect::<String>())
        .filter(|provider| !provider.is_empty())
        .collect();
    edit(&mut providers);
    providers.sort();
    providers.dedup();

    let list: String = providers.iter().map(|provider| format!("    {provider},\n")).collect();
    fs::write(
        path,
        format!("{}{{\n{list}}}{}", &contents[..open], &contents[close + 1..]),
    )?;
    Ok(())
}

/// Add a line to the module provider's `register` method.
pub fn register_line(module: &Local, line: &str) -> laravel::Result<()> {
    insert_after(
        &module.join("src/lib.rs"),
        REGISTER_MARKER,
        &format!("        {line}\n"),
    )
}

/// The name of the application's package, read from its `Cargo.toml`.
pub fn app_package_name() -> laravel::Result<String> {
    let manifest = fs::read_to_string("Cargo.toml")
        .map_err(|_| laravel::Error::msg("Run module commands from the application's root directory."))?;

    manifest
        .lines()
        .find_map(|line| line.strip_prefix("name = \""))
        .map(|name| name.trim_end_matches('"').to_owned())
        .ok_or_else(|| laravel::Error::msg("The application's `Cargo.toml` has no package name."))
}

/// The migration files of a module, oldest first.
pub fn migration_files(module: &Local) -> laravel::Result<Vec<PathBuf>> {
    let Ok(entries) = fs::read_dir(module.join("database/migrations")) else {
        return Ok(Vec::new());
    };

    let mut files: Vec<_> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.extension().is_some_and(|extension| extension == "rs"))
        .collect();
    files.sort();

    Ok(files)
}

/// A migration's name, as the `migrations` table records it.
pub fn migration_name(path: &Path) -> String {
    path.file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or_default()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::edit_registry;

    fn edited(registry: &str, edit: impl FnOnce(&mut Vec<String>)) -> String {
        let path = std::env::temp_dir().join(format!("registry-{}-{}.rs", std::process::id(), registry.len()));
        std::fs::write(&path, registry).unwrap();
        edit_registry(&path, edit).unwrap();
        let result = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        result
    }

    #[test]
    fn the_registry_is_edited_however_rustfmt_laid_it_out() {
        let expected = "// list\nlaravel_rust_modules::modules! {\n    blog::BlogServiceProvider,\n}\n";
        let add = |providers: &mut Vec<String>| providers.push("blog::BlogServiceProvider".to_owned());

        assert_eq!(edited("// list\nlaravel_rust_modules::modules! {}\n", add), expected);
        assert_eq!(edited("// list\nlaravel_rust_modules::modules! {\n}\n", add), expected);
        assert_eq!(
            edited(
                "// list\nlaravel_rust_modules::modules! { blog::BlogServiceProvider }\n",
                add
            ),
            expected
        );
    }

    #[test]
    fn providers_are_removed_from_the_registry() {
        let registry =
            "laravel_rust_modules::modules! {\n    blog::BlogServiceProvider,\n    shop::ShopServiceProvider,\n}\n";
        let result = edited(registry, |providers| {
            providers.retain(|provider| !provider.starts_with("blog::"))
        });

        assert_eq!(
            result,
            "laravel_rust_modules::modules! {\n    shop::ShopServiceProvider,\n}\n"
        );
    }
}
