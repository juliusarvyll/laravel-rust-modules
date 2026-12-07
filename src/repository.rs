use std::fs;
use std::path::{Path, PathBuf};

use laravel::str::Str;
use serde_json::Value;

use crate::activator::Statuses;
use crate::events::{ModuleDisabled, ModuleDisabling, ModuleEnabled, ModuleEnabling};
use crate::manifest::Manifest;

/// A module compiled into the application, as the `modules!` registry lists it.
#[derive(Debug, Clone, Copy)]
pub struct Compiled {
    pub name: &'static str,
    pub crate_name: &'static str,
    pub manifest: &'static str,
}

/// One module, the counterpart of nwidart's `Nwidart\Modules\Module`.
#[derive(Debug, Clone)]
pub struct Module {
    manifest: Manifest,
    crate_name: String,
    path: PathBuf,
    enabled: bool,
}

impl Module {
    pub fn name(&self) -> &str {
        &self.manifest.name
    }

    pub fn lower_name(&self) -> String {
        self.manifest.name.to_lowercase()
    }

    pub fn studly_name(&self) -> String {
        self.manifest.name.studly()
    }

    pub fn snake_name(&self) -> String {
        self.manifest.name.snake()
    }

    pub fn kebab_name(&self) -> String {
        self.manifest.name.kebab()
    }

    pub fn alias(&self) -> &str {
        &self.manifest.alias
    }

    pub fn description(&self) -> &str {
        &self.manifest.description
    }

    pub fn keywords(&self) -> &[String] {
        &self.manifest.keywords
    }

    pub fn priority(&self) -> i64 {
        self.manifest.priority
    }

    /// The names of the modules this one requires.
    pub fn requires(&self) -> &[String] {
        &self.manifest.requires
    }

    /// Any other key of `module.json`.
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.manifest.extra.get(key)
    }

    /// A `[package]` key of the module's `Cargo.toml`, like nwidart's `getComposerAttr`.
    pub fn cargo_attr(&self, key: &str) -> Option<String> {
        let manifest = fs::read_to_string(self.path.join("Cargo.toml")).ok()?;
        let prefix = format!("{key} = ");

        manifest
            .lines()
            .skip_while(|line| line.trim() != "[package]")
            .skip(1)
            .take_while(|line| !line.starts_with('['))
            .find_map(|line| line.strip_prefix(&prefix))
            .map(|value| value.trim().trim_matches('"').to_owned())
    }

    pub fn crate_name(&self) -> &str {
        &self.crate_name
    }

    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// A path inside the module, like nwidart's `getExtraPath`.
    pub fn extra_path(&self, path: &str) -> PathBuf {
        self.path.join(path)
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn is_disabled(&self) -> bool {
        !self.enabled
    }

    pub fn is_status(&self, enabled: bool) -> bool {
        self.enabled == enabled
    }

    fn matches(&self, name: &str) -> bool {
        let name = name.to_lowercase();
        self.manifest.name.to_lowercase() == name
            || self.manifest.alias.to_lowercase() == name
            || self.crate_name == name.snake()
    }
}

/// The application's modules, the counterpart of nwidart's `Module` facade.
///
/// Resolve it with `Inject<Modules>`.
#[derive(Debug, Clone, Default)]
pub struct Modules {
    modules: Vec<Module>,
    root: PathBuf,
    statuses_file: PathBuf,
}

impl Modules {
    /// The compiled modules, with their status read from the statuses file.
    pub fn load(compiled: Vec<Compiled>) -> Self {
        let root = PathBuf::from(env_or("MODULES_PATH", "Modules"));
        let statuses_file = PathBuf::from(env_or("MODULES_STATUSES_FILE", "modules_statuses.json"));
        let statuses = Statuses::read(&statuses_file);

        let modules = compiled
            .into_iter()
            .map(|compiled| {
                let manifest = Manifest::parse(compiled.manifest).unwrap_or_else(|_| Manifest {
                    name: compiled.name.to_owned(),
                    ..Manifest::default()
                });

                Module {
                    enabled: statuses.is_enabled(compiled.name),
                    path: root.join(compiled.name),
                    crate_name: compiled.crate_name.to_owned(),
                    manifest,
                }
            })
            .collect();

        Self {
            modules,
            root,
            statuses_file,
        }
    }

    pub fn all(&self) -> &[Module] {
        &self.modules
    }

    /// Every module, in boot order: by `priority`, then by name.
    pub fn ordered(&self) -> Vec<&Module> {
        let mut modules: Vec<_> = self.modules.iter().collect();
        modules.sort_by(|a, b| a.priority().cmp(&b.priority()).then_with(|| a.name().cmp(b.name())));
        modules
    }

    pub fn enabled(&self) -> Vec<&Module> {
        self.by_status(true)
    }

    pub fn disabled(&self) -> Vec<&Module> {
        self.by_status(false)
    }

    pub fn by_status(&self, enabled: bool) -> Vec<&Module> {
        self.ordered()
            .into_iter()
            .filter(|module| module.is_status(enabled))
            .collect()
    }

    /// Find a module by its name, alias, or crate name, ignoring case.
    pub fn find(&self, name: &str) -> Option<&Module> {
        self.modules.iter().find(|module| module.matches(name))
    }

    pub fn find_or_fail(&self, name: &str) -> laravel::Result<&Module> {
        self.find(name)
            .ok_or_else(|| laravel::Error::msg(format!("Module `{name}` does not exist.")))
    }

    pub fn has(&self, name: &str) -> bool {
        self.find(name).is_some()
    }

    pub fn is_enabled(&self, name: &str) -> bool {
        self.find(name).is_some_and(Module::is_enabled)
    }

    pub fn is_disabled(&self, name: &str) -> bool {
        self.find(name).is_some_and(Module::is_disabled)
    }

    pub fn count(&self) -> usize {
        self.modules.len()
    }

    /// The modules that the named module requires.
    pub fn requirements(&self, name: &str) -> laravel::Result<Vec<&Module>> {
        self.find_or_fail(name)?
            .requires()
            .iter()
            .map(|required| self.find_or_fail(required))
            .collect()
    }

    /// The folder holding the modules.
    pub fn path(&self) -> &Path {
        &self.root
    }

    /// A path inside a module's folder, like nwidart's `module_path()` helper.
    pub fn module_path(&self, name: &str, path: &str) -> laravel::Result<PathBuf> {
        Ok(self.find_or_fail(name)?.extra_path(path))
    }

    /// The URL of a module asset written as `module:path`, such as `blog:img/logo.png`.
    pub fn asset(&self, asset: &str) -> laravel::Result<String> {
        let (name, path) = asset
            .split_once(':')
            .ok_or_else(|| laravel::Error::msg(format!("Write the asset as `module:path`, not `{asset}`.")))?;
        let module = self.find_or_fail(name)?;

        Ok(format!(
            "/vendor/{}/{}",
            module.lower_name(),
            path.trim_start_matches('/')
        ))
    }

    /// Enable a module, dispatching `ModuleEnabling` and `ModuleEnabled` around the change.
    pub async fn enable(&self, name: &str) -> laravel::Result<()> {
        let module = self.find_or_fail(name)?.name().to_owned();

        ModuleEnabling { module: module.clone() }.dispatch().await?;
        self.set_status(&module, true)?;
        ModuleEnabled { module }.dispatch().await?;

        Ok(())
    }

    /// Disable a module, dispatching `ModuleDisabling` and `ModuleDisabled` around the change.
    pub async fn disable(&self, name: &str) -> laravel::Result<()> {
        let module = self.find_or_fail(name)?.name().to_owned();

        ModuleDisabling { module: module.clone() }.dispatch().await?;
        self.set_status(&module, false)?;
        ModuleDisabled { module }.dispatch().await?;

        Ok(())
    }

    fn set_status(&self, module: &str, enabled: bool) -> laravel::Result<()> {
        let mut statuses = Statuses::read(&self.statuses_file);
        statuses.set(module, enabled);
        statuses.write(&self.statuses_file)
    }
}

fn env_or(key: &str, default: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| default.to_owned())
}
