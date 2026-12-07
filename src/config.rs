use laravel::config::Section;

/// Settings for the module system, the counterpart of nwidart's `config/modules.php`.
#[derive(Debug, Clone, Section)]
pub struct ModulesConfig {
    /// Where modules live, relative to the application's root.
    #[env("MODULES_PATH", default = "Modules")]
    pub path: String,
    /// The file recording which modules are enabled.
    #[env("MODULES_STATUSES_FILE", default = "modules_statuses.json")]
    pub statuses_file: String,
    /// Where `module:publish-stubs` writes stubs; generators prefer a stub found here.
    #[env("MODULES_STUBS_PATH", default = "stubs/modules")]
    pub stubs_path: String,
    /// Where published module assets go, served at `/vendor/<module>/...`.
    #[env("MODULES_ASSETS_PATH", default = "public/vendor")]
    pub assets_path: String,
    /// The application file holding the `modules!` registry.
    #[env("MODULES_REGISTRY_FILE", default = "src/modules.rs")]
    pub registry_file: String,
    /// Where `module:use` remembers the module in use.
    #[env("MODULES_USED_FILE", default = "storage/app/modules/modules.used")]
    pub used_file: String,
    /// The user model that generated policies and notifications refer to.
    #[env("MODULES_USER_MODEL", default = "crate::models::User")]
    pub user_model: String,
    /// The author written into each new module's `Cargo.toml`, like nwidart's `composer.author`.
    #[env("MODULE_AUTHOR_NAME", default = "")]
    pub author_name: String,
    #[env("MODULE_AUTHOR_EMAIL", default = "")]
    pub author_email: String,
}
