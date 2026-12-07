use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use laravel::config::Section;
use laravel::console::{Console, command};
use laravel::str::Str;

use crate::config::ModulesConfig;
use crate::events::{
    ModuleCreated, ModuleCreating, ModuleDeleted, ModuleDeleting, ModuleDisabled, ModuleDisabling, ModuleEnabled,
    ModuleEnabling, ModuleUnused, ModuleUsed,
};
use crate::manifest::Manifest;
use crate::support::{
    self, DEPENDENCY_MARKER, Local, REGISTRY_MARKER, app_package_name, fill, insert_after, installed, remove_lines,
    resolve, resolve_many, statuses, stub, write,
};

/// Prepare the application for modules: the modules folder, statuses file, and registry.
#[command("module:setup")]
pub async fn setup(console: &mut Console, config: Section<ModulesConfig>) -> laravel::Result<()> {
    fs::create_dir_all(&config.path)?;

    if !Path::new(&config.statuses_file).exists() {
        statuses(&config).write(&config.statuses_file)?;
        console.success(format!("Created `{}`.", config.statuses_file));
    }

    if !Path::new(&config.registry_file).exists() {
        write(
            Path::new(&config.registry_file),
            &format!(
                "// `module:make` and `module:delete` keep this list in step with `{}/`.\n{REGISTRY_MARKER}}}\n",
                config.path
            ),
        )?;
        console.success(format!("Created `{}`.", config.registry_file));
    }

    let manifest = fs::read_to_string("Cargo.toml")?;
    if !manifest.contains(DEPENDENCY_MARKER) {
        console.warn(format!(
            "Add the line `{}` at the end of `[dependencies]` in `Cargo.toml`.",
            DEPENDENCY_MARKER.trim_end()
        ));
    }
    if !manifest.contains(&format!("\"{}/*\"", config.path)) {
        console.warn(format!(
            "Add `\"{}/*\"` to `[workspace] members` in `Cargo.toml`.",
            config.path
        ));
    }

    console.success("Modules are set up.");

    Ok(())
}

/// Create new modules.
#[command("module:make")]
#[allow(clippy::too_many_arguments)]
pub async fn make(
    /// The names of the modules, such as `Students`.
    #[arg(required = true)]
    names: Vec<String>,
    /// Create only the provider, models, migrations, and seeders: no routes, handlers, or pages.
    #[arg(short, long)]
    plain: bool,
    /// Create web routes and pages only.
    #[arg(long, conflicts_with = "api")]
    web: bool,
    /// Create API routes only.
    #[arg(long)]
    api: bool,
    /// Create the module disabled.
    #[arg(short, long)]
    disabled: bool,
    /// Replace a module that already exists.
    #[arg(long)]
    force: bool,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    let (web, api) = match (plain, web, api) {
        (true, _, _) => (false, false),
        (_, true, false) => (true, false),
        (_, false, true) => (false, true),
        _ => (true, true),
    };

    for name in names {
        let module = Local::named(&name, &config);

        if module.path().exists() {
            if !force {
                console.error(format!(
                    "Module `{}` already exists. Pass `--force` to replace it.",
                    module.name
                ));
                return Ok(1);
            }
            fs::remove_dir_all(module.path())?;
        }

        ModuleCreating {
            module: module.name.clone(),
        }
        .dispatch()
        .await?;
        scaffold(&module, web, api, &config)?;
        register(&module, &config)?;

        let mut statuses = statuses(&config);
        statuses.set(&module.name, !disabled);
        statuses.write(&config.statuses_file)?;
        ModuleCreated {
            module: module.name.clone(),
        }
        .dispatch()
        .await?;

        console.success(format!(
            "Module `{}` created at `{}`.",
            module.name,
            module.path().display()
        ));
    }

    console.note(
        "Next steps",
        "Rebuild the application (`laravel dev` does it for you), then run `laravel module:migrate`.",
    );

    Ok(0)
}

fn scaffold(module: &Local, web: bool, api: bool, config: &ModulesConfig) -> laravel::Result<()> {
    let depth = Path::new(&config.path).components().count() + 1;
    let authors = match (config.author_name.as_str(), config.author_email.as_str()) {
        ("", _) => String::new(),
        (name, "") => format!("{name:?}"),
        (name, email) => format!("\"{name} <{email}>\""),
    };

    let mut replacements = module.replacements();
    replacements.extend([
        ("APP_NAME", app_package_name()?),
        ("APP_PATH", vec![".."; depth].join("/")),
        ("AUTHORS", authors),
        ("MODS", mods(web || api)),
        ("ROUTES", routes(web, api)),
    ]);

    let mut files = vec![
        ("Cargo.toml", "module/cargo"),
        ("module.json", "module/json"),
        ("build.rs", "module/build"),
        ("README.md", "module/readme"),
        ("src/lib.rs", "module/lib"),
        ("database/seeders/mod.rs", "module/seeders"),
    ];
    match (web, api) {
        (true, true) => files.push(("src/routes.rs", "module/routes")),
        (true, false) => files.push(("src/routes.rs", "module/routes-web")),
        (false, true) => files.push(("src/routes.rs", "module/routes-api")),
        (false, false) => {}
    }
    if web {
        files.extend([
            ("src/http/handlers/home.rs", "module/home-handler"),
            ("resources/js/pages/Home.tsx", "module/home-page"),
            ("tests/web.rs", "module/test-web"),
        ]);
    }
    if api {
        files.extend([
            ("src/http/handlers/info.rs", "module/info-handler"),
            ("tests/api.rs", "module/test-api"),
        ]);
    }

    for (path, name) in files {
        write(&module.join(path), &fill(&stub(name, config), &replacements))?;
    }

    if web || api {
        write(&module.join("src/http/mod.rs"), "pub mod handlers;\n")?;
        let handlers: String = [(web, "home"), (api, "info")]
            .iter()
            .filter(|(wanted, _)| *wanted)
            .map(|(_, name)| format!("pub mod {name};\n"))
            .collect();
        write(&module.join("src/http/handlers/mod.rs"), &handlers)?;
    }
    write(&module.join("src/models/mod.rs"), "")?;
    for keep in ["database/migrations", "resources/views", "public"] {
        write(&module.join(keep).join(".gitkeep"), "")?;
    }

    Ok(())
}

fn mods(http: bool) -> String {
    let mut mods = String::new();
    if http {
        mods.push_str("pub mod http;\n");
    }
    mods.push_str("pub mod models;\n");
    if http {
        mods.push_str("pub mod routes;\n");
    }
    mods.push_str("#[path = \"../database/seeders/mod.rs\"]\npub mod seeders;\n");
    mods
}

fn routes(web: bool, api: bool) -> String {
    let mut routes = String::new();
    if web {
        routes.push_str("        app.routing().web(routes::web);\n");
    }
    if api {
        routes.push_str("        app.routing().api(routes::api);\n");
    }
    routes
}

/// Add a module to the app's dependencies and to the registry.
fn register(module: &Local, config: &ModulesConfig) -> laravel::Result<()> {
    insert_after(
        Path::new("Cargo.toml"),
        DEPENDENCY_MARKER,
        &format!(
            "{} = {{ path = \"{}\" }}\n",
            module.crate_name(),
            module.path().display()
        ),
    )?;
    insert_after(
        Path::new(&config.registry_file),
        REGISTRY_MARKER,
        &format!("    {}::{}ServiceProvider,\n", module.crate_name(), module.name),
    )
}

fn unregister(module: &Local, config: &ModulesConfig) -> laravel::Result<()> {
    remove_lines(Path::new("Cargo.toml"), &format!("{} = {{ path =", module.crate_name()))?;
    remove_lines(
        Path::new(&config.registry_file),
        &format!("    {}::", module.crate_name()),
    )
}

/// List the modules.
#[command("module:list")]
pub async fn list(
    /// Show only `enabled`, `disabled`, or `ordered` (by priority) modules.
    #[arg(long, value_name = "FILTER")]
    only: Option<String>,
    /// Sort `asc` or `desc`.
    #[arg(long, default_value = "asc")]
    direction: String,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    let statuses = statuses(&config);
    let mut rows = Vec::new();

    for module in installed(&config)? {
        let manifest = read_manifest(&module);
        let enabled = statuses.is_enabled(&module.name);
        rows.push((module, manifest, enabled));
    }

    match only.as_deref() {
        None => {}
        Some("enabled") => rows.retain(|(_, _, enabled)| *enabled),
        Some("disabled") => rows.retain(|(_, _, enabled)| !*enabled),
        Some("ordered") => rows.sort_by(|a, b| a.1.priority.cmp(&b.1.priority).then_with(|| a.0.name.cmp(&b.0.name))),
        Some(other) => {
            console.error(format!(
                "Unknown filter `{other}`. Use `enabled`, `disabled`, or `ordered`."
            ));
            return Ok(1);
        }
    }
    if direction.eq_ignore_ascii_case("desc") {
        rows.reverse();
    }

    if rows.is_empty() {
        console.info("No modules found. Create one with `laravel module:make <Name>`.");
        return Ok(0);
    }

    console.table(
        ["Name", "Status", "Priority", "Path"],
        rows.iter().map(|(module, manifest, enabled)| {
            [
                module.name.clone(),
                if *enabled { "Enabled" } else { "Disabled" }.to_owned(),
                manifest.priority.to_string(),
                module.path().display().to_string(),
            ]
        }),
    );

    Ok(0)
}

fn read_manifest(module: &Local) -> Manifest {
    fs::read_to_string(module.join("module.json"))
        .ok()
        .and_then(|json| Manifest::parse(&json).ok())
        .unwrap_or_default()
}

/// Enable modules, or every module when none are named.
#[command("module:enable")]
pub async fn enable(
    /// The modules' names.
    names: Vec<String>,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    toggle(&names, true, console, &config).await
}

/// Disable modules, or every module when none are named.
#[command("module:disable")]
pub async fn disable(
    /// The modules' names.
    names: Vec<String>,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    toggle(&names, false, console, &config).await
}

async fn toggle(names: &[String], enabled: bool, console: &mut Console, config: &ModulesConfig) -> laravel::Result<u8> {
    let Some(modules) = resolve_many(names, config, console)? else {
        return Ok(1);
    };

    let all = installed(config)?;
    let mut statuses = statuses(config);

    for module in modules {
        let manifest = read_manifest(&module);

        if enabled {
            let missing: Vec<_> = manifest
                .requires
                .iter()
                .filter(|required| !all.iter().any(|other| other.name.eq_ignore_ascii_case(required)))
                .collect();
            if !missing.is_empty() {
                console.warn(format!(
                    "`{}` requires modules that don't exist: {missing:?}.",
                    module.name
                ));
            }
        } else {
            let dependents: Vec<_> = all
                .iter()
                .filter(|other| statuses.is_enabled(&other.name))
                .filter(|other| {
                    read_manifest(other)
                        .requires
                        .iter()
                        .any(|name| name.eq_ignore_ascii_case(&module.name))
                })
                .map(|other| other.name.clone())
                .collect();
            if !dependents.is_empty() {
                console.warn(format!(
                    "Enabled modules require `{}`: {}.",
                    module.name,
                    dependents.join(", ")
                ));
            }
        }

        let name = module.name.clone();
        if enabled {
            ModuleEnabling { module: name.clone() }.dispatch().await?;
        } else {
            ModuleDisabling { module: name.clone() }.dispatch().await?;
        }

        statuses.set(&name, enabled);
        statuses.write(&config.statuses_file)?;

        if enabled {
            ModuleEnabled { module: name.clone() }.dispatch().await?;
            console.success(format!("Module `{name}` enabled."));
        } else {
            ModuleDisabled { module: name.clone() }.dispatch().await?;
            console.success(format!("Module `{name}` disabled."));
        }
    }

    console.info("Restart the application to apply the change.");

    Ok(0)
}

/// Delete a module and everything in its folder.
#[command("module:delete")]
pub async fn delete(
    /// The module's name.
    name: String,
    /// Delete without asking for confirmation.
    #[arg(short, long)]
    force: bool,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    let Some(module) = resolve(Some(&name), &config, console)? else {
        return Ok(1);
    };

    let question = format!("Delete `{}` and all of its files?", module.path().display());
    if !force && !console.confirm(question).default(false).await? {
        return Ok(1);
    }

    ModuleDeleting {
        module: module.name.clone(),
    }
    .dispatch()
    .await?;

    unregister(&module, &config)?;
    fs::remove_dir_all(module.path())?;

    let mut statuses = statuses(&config);
    statuses.remove(&module.name);
    statuses.write(&config.statuses_file)?;

    if support::used(&config).is_some_and(|used| used.eq_ignore_ascii_case(&module.name)) {
        fs::remove_file(&config.used_file)?;
    }

    ModuleDeleted {
        module: module.name.clone(),
    }
    .dispatch()
    .await?;
    console.success(format!("Module `{}` deleted.", module.name));

    Ok(0)
}

/// Use a module for the commands that follow, so they can leave out its name.
#[command("module:use")]
pub async fn use_module(
    /// The module's name.
    name: String,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    let Some(module) = resolve(Some(&name), &config, console)? else {
        return Ok(1);
    };

    write(Path::new(&config.used_file), &module.name)?;
    ModuleUsed {
        module: module.name.clone(),
    }
    .dispatch()
    .await?;
    console.success(format!("Using module `{}`.", module.name));

    Ok(0)
}

/// Forget the module chosen with `module:use`.
#[command("module:unuse")]
pub async fn unuse(console: &mut Console, config: Section<ModulesConfig>) -> laravel::Result<()> {
    if let Some(module) = support::used(&config) {
        fs::remove_file(&config.used_file)?;
        ModuleUnused { module }.dispatch().await?;
    }

    console.success("No module in use.");

    Ok(())
}

/// Rebuild the registry and the app's module dependencies from the modules on disk.
#[command("module:dump")]
pub async fn dump(console: &mut Console, config: Section<ModulesConfig>) -> laravel::Result<()> {
    let modules = installed(&config)?;

    let manifest = fs::read_to_string("Cargo.toml")?;
    let manifest = drop_module_lines(&manifest, |line| {
        line.contains("{ path = \"") && line.contains(&format!("\"{}/", config.path))
    });
    fs::write("Cargo.toml", manifest)?;

    let registry = fs::read_to_string(&config.registry_file)?;
    let registry = drop_module_lines(&registry, |line| {
        line.starts_with("    ") && line.trim_end().ends_with("ServiceProvider,")
    });
    fs::write(&config.registry_file, registry)?;

    for module in modules.iter().rev() {
        register(module, &config)?;
    }

    console.success(format!("Registered {} module(s).", modules.len()));

    Ok(())
}

fn drop_module_lines(contents: &str, is_module_line: impl Fn(&str) -> bool) -> String {
    contents
        .split_inclusive('\n')
        .filter(|line| !is_module_line(line))
        .collect()
}

/// Update the dependencies of modules, or of every module.
#[command("module:update")]
pub async fn update(
    /// The modules' names.
    names: Vec<String>,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    let Some(modules) = resolve_many(&names, &config, console)? else {
        return Ok(1);
    };

    let mut packages = Vec::new();
    for module in &modules {
        packages.extend(own_dependencies(&module.join("Cargo.toml")));
    }
    packages.sort();
    packages.dedup();

    if packages.is_empty() {
        console.info("The modules use only workspace dependencies; run `cargo update` to update those.");
        return Ok(0);
    }

    let mut cargo = Command::new("cargo");
    cargo.arg("update");
    for package in &packages {
        cargo.args(["-p", package]);
    }

    console.step(format!("Updating {}...", packages.join(", ")));
    Ok(if cargo.status()?.success() { 0 } else { 1 })
}

/// The dependencies a module declares itself rather than taking from the workspace.
fn own_dependencies(manifest: &Path) -> Vec<String> {
    let Ok(manifest) = fs::read_to_string(manifest) else {
        return Vec::new();
    };

    manifest
        .lines()
        .skip_while(|line| line.trim() != "[dependencies]")
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .filter(|line| !line.contains("workspace") && !line.contains("path ="))
        .filter_map(|line| line.split_once('=').map(|(name, _)| name.trim().to_owned()))
        .filter(|name| !name.is_empty() && !name.starts_with('#'))
        .collect()
}

/// Clear the compiled build of modules, or of every module, so the next build starts fresh.
#[command("module:clear-compiled")]
pub async fn clear_compiled(
    /// The modules' names.
    names: Vec<String>,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    let Some(modules) = resolve_many(&names, &config, console)? else {
        return Ok(1);
    };

    for module in modules {
        let status = Command::new("cargo")
            .args(["clean", "-p", &module.crate_name()])
            .status()?;
        if !status.success() {
            return Ok(1);
        }
        console.success(format!("Cleared `{}`.", module.name));
    }

    Ok(0)
}

/// Show a module model's fields and relationships.
#[command("module:show-model")]
pub async fn show_model(
    /// The model's name, such as `Post`.
    model: String,
    /// The module's name.
    module: Option<String>,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    let Some(module) = resolve(module.as_deref(), &config, console)? else {
        return Ok(1);
    };

    let path: PathBuf = module.join(format!("src/models/{}.rs", model.snake()));
    let Ok(source) = fs::read_to_string(&path) else {
        console.error(format!("`{}` does not exist.", path.display()));
        return Ok(1);
    };

    let model = model.studly();
    let Some(body) = source
        .split_once(&format!("pub struct {model} {{"))
        .and_then(|(_, rest)| rest.split_once("\n}"))
        .map(|(body, _)| body)
    else {
        console.error(format!("`{}` has no `pub struct {model}`.", path.display()));
        return Ok(1);
    };

    let mut fields = Vec::new();
    let mut relations = Vec::new();
    let mut attributes = Vec::new();

    for line in body.lines().map(str::trim) {
        if let Some(attribute) = line.strip_prefix("#[").and_then(|line| line.strip_suffix(']')) {
            attributes.push(attribute.to_owned());
        } else if let Some((name, kind)) = line.strip_prefix("pub ").and_then(|line| line.split_once(':')) {
            let kind = kind.trim().trim_end_matches(',').to_owned();
            let relation = attributes.iter().find(|attribute| {
                ["belongs_to", "has_many", "has_one", "belongs_to_many"]
                    .iter()
                    .any(|relation| attribute.starts_with(relation))
            });

            match relation {
                Some(relation) => relations.push([name.trim().to_owned(), relation.clone(), kind]),
                None => fields.push([name.trim().to_owned(), kind, attributes.join(", ")]),
            }
            attributes.clear();
        }
    }

    console.line(format!("{model} ({})", path.display()));
    console.new_line();
    console.table(["Field", "Type", "Attributes"], fields);
    if !relations.is_empty() {
        console.new_line();
        console.table(["Relationship", "Kind", "Type"], relations);
    }

    Ok(0)
}
