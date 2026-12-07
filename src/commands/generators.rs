use std::fs;
use std::path::Path;

use laravel::config::Section;
use laravel::console::{Console, command};
use laravel::str::Str;
use laravel::time::Dates;

use crate::config::ModulesConfig;
use crate::support::{Local, append, create, declare_mod, fill, insert_after, register_line, resolve, stub, wire_file};

type Replacements = Vec<(&'static str, String)>;

/// What every generator works with: the target module and its stub replacements.
struct Generator<'a> {
    module: Local,
    config: &'a ModulesConfig,
    force: bool,
}

impl<'a> Generator<'a> {
    async fn new(
        module: Option<String>,
        force: bool,
        config: &'a ModulesConfig,
        console: &mut Console,
    ) -> laravel::Result<Option<Self>> {
        Ok(resolve(module.as_deref(), config, console)?.map(|module| Self { module, config, force }))
    }

    fn replacements(&self, class: &str) -> Replacements {
        let mut replacements = self.module.replacements();
        replacements.extend([
            ("CLASS", class.to_owned()),
            ("KEBAB_CLASS", class.kebab()),
            ("FUNCTION", class.snake()),
            ("TITLE", class.headline()),
        ]);
        replacements
    }

    fn with_model(&self, mut replacements: Replacements, model: &str) -> Replacements {
        let model = model.studly();
        replacements.extend([
            ("MODEL_SNAKE", model.snake()),
            ("PLURAL_MODEL_SNAKE", model.snake().plural()),
            ("MODEL", model),
        ]);
        replacements
    }

    fn with_user(&self, mut replacements: Replacements) -> Replacements {
        let path = self.config.user_model.clone();
        let name = path.rsplit("::").next().unwrap_or(&path).to_owned();
        replacements.extend([("USER_PATH", path), ("USER_NAME", name)]);
        replacements
    }

    /// Write `src/<folder>/<file>.rs` from a stub and make it reachable from `lib.rs`.
    fn rust(
        &self,
        folder: &str,
        file: &str,
        stub_name: &str,
        replacements: &Replacements,
        console: &mut Console,
    ) -> laravel::Result<bool> {
        let path = self.module.join(format!("src/{folder}/{file}.rs"));
        let contents = fill(&stub(stub_name, self.config), replacements);

        if !create(&path, &contents, self.force, console)? {
            return Ok(false);
        }
        wire_file(&self.module, folder, file, folder != "scopes")?;
        Ok(true)
    }

    /// Write a non-Rust file inside the module from a stub.
    fn file(
        &self,
        path: &str,
        stub_name: &str,
        replacements: &Replacements,
        console: &mut Console,
    ) -> laravel::Result<bool> {
        let contents = fill(&stub(stub_name, self.config), replacements);
        create(&self.module.join(path), &contents, self.force, console)
    }
}

/// Replace a replacement's value, or add it.
fn set(replacements: &mut Replacements, key: &'static str, value: String) {
    replacements.retain(|(existing, _)| *existing != key);
    replacements.push((key, value));
}

fn status(created: bool) -> u8 {
    if created { 0 } else { 1 }
}

/// Strip a suffix such as `Policy` from a name to find its model, as in `PostPolicy`.
fn model_from(name: &str, suffix: &str) -> String {
    let name = name.studly();
    name.strip_suffix(suffix)
        .filter(|model| !model.is_empty())
        .unwrap_or(&name)
        .to_owned()
}

macro_rules! simple_generator {
    ($(#[$doc:meta])* $command:literal, $function:ident, $folder:literal, $stub:literal) => {
        $(#[$doc])*
        #[command($command)]
        pub async fn $function(
            /// The name, such as `PublishPost`.
            name: String,
            /// The module's name. Defaults to the module chosen with `module:use`.
            module: Option<String>,
            /// Overwrite the file if it exists.
            #[arg(long)]
            force: bool,
            console: &mut Console,
            config: Section<ModulesConfig>,
        ) -> laravel::Result<u8> {
            let Some(generator) = Generator::new(module, force, &config, console).await? else {
                return Ok(1);
            };

            let class = name.studly();
            let replacements = generator.replacements(&class);
            Ok(status(generator.rust($folder, &class.snake(), $stub, &replacements, console)?))
        }
    };
}

simple_generator!(
    /// Create an action: one task with a `handle` method.
    "module:make-action",
    make_action,
    "actions",
    "action"
);
simple_generator!(
    /// Create a value object stored in a JSON column, the counterpart of a custom cast.
    "module:make-cast",
    make_cast,
    "casts",
    "cast"
);
simple_generator!(
    /// Create a broadcast channel authorization.
    "module:make-channel",
    make_channel,
    "channels",
    "channel"
);
simple_generator!(
    /// Create a plain struct.
    "module:make-class",
    make_class,
    "classes",
    "class"
);
simple_generator!(
    /// Create an enum that a model column can store.
    "module:make-enum",
    make_enum,
    "enums",
    "enum"
);
simple_generator!(
    /// Create an event.
    "module:make-event",
    make_event,
    "events",
    "event"
);
simple_generator!(
    /// Create a helper function.
    "module:make-helper",
    make_helper,
    "helpers",
    "helper"
);
simple_generator!(
    /// Create a trait that other types implement, the counterpart of an interface.
    "module:make-interface",
    make_interface,
    "contracts",
    "interface"
);
simple_generator!(
    /// Create a job middleware.
    "module:make-job-middleware",
    make_job_middleware,
    "jobs/middleware",
    "job-middleware"
);
simple_generator!(
    /// Create an HTTP middleware.
    "module:make-middleware",
    make_middleware,
    "http/middleware",
    "middleware"
);
simple_generator!(
    /// Create a service, registered as a singleton you resolve with `Inject<T>`.
    "module:make-service",
    make_service,
    "services",
    "service"
);
simple_generator!(
    /// Create a trait with shared behaviour.
    "module:make-trait",
    make_trait,
    "traits",
    "trait"
);

/// Create a console command.
#[command("module:make-command")]
pub async fn make_command(
    /// The name, such as `SendReports`.
    name: String,
    /// The module's name.
    module: Option<String>,
    /// The command's name, such as `reports:send`. Defaults to `<module>:<name>`.
    #[arg(long = "command", value_name = "NAME")]
    command_name: Option<String>,
    #[arg(long)] force: bool,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    let Some(generator) = Generator::new(module, force, &config, console).await? else {
        return Ok(1);
    };

    let class = name.studly();
    let command_name = command_name.unwrap_or_else(|| format!("{}:{}", generator.module.lower_name(), class.kebab()));
    let mut replacements = generator.replacements(&class);
    replacements.extend([("COMMAND_NAME", command_name), ("DESCRIPTION", class.headline())]);

    Ok(status(generator.rust(
        "console",
        &class.snake(),
        "command",
        &replacements,
        console,
    )?))
}

/// Create an error type with an HTTP status, the counterpart of an exception.
#[command("module:make-exception")]
pub async fn make_exception(
    /// The name, such as `BookingConflict`.
    name: String,
    module: Option<String>,
    /// The error's message.
    #[arg(long)]
    message: Option<String>,
    #[arg(long)] force: bool,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    let Some(generator) = Generator::new(module, force, &config, console).await? else {
        return Ok(1);
    };

    let class = name.studly();
    let mut replacements = generator.replacements(&class);
    replacements.push(("MESSAGE", message.unwrap_or_else(|| class.headline())));

    Ok(status(generator.rust(
        "errors",
        &class.snake(),
        "exception",
        &replacements,
        console,
    )?))
}

/// Create a queued job, or with `--sync` a job that runs where it's called.
#[command("module:make-job")]
pub async fn make_job(
    /// The name, such as `SendWelcomeEmail`.
    name: String,
    module: Option<String>,
    /// Run without the queue.
    #[arg(long)]
    sync: bool,
    #[arg(long)] force: bool,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    let Some(generator) = Generator::new(module, force, &config, console).await? else {
        return Ok(1);
    };

    let class = name.studly();
    let replacements = generator.replacements(&class);
    let stub_name = if sync { "job-sync" } else { "job" };

    Ok(status(generator.rust(
        "jobs",
        &class.snake(),
        stub_name,
        &replacements,
        console,
    )?))
}

/// Create an event listener.
#[command("module:make-listener")]
pub async fn make_listener(
    /// The name, such as `SendWelcomeEmail`.
    name: String,
    module: Option<String>,
    /// The event it listens for, from the module's `events`.
    #[arg(long, required = true)]
    event: String,
    /// Run the listener on the queue.
    #[arg(long)]
    queued: bool,
    #[arg(long)] force: bool,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    let Some(generator) = Generator::new(module, force, &config, console).await? else {
        return Ok(1);
    };

    let class = name.studly();
    let mut replacements = generator.replacements(&class);
    replacements.extend([
        ("EVENT", event.studly()),
        ("QUEUED", if queued { "(queued)" } else { "" }.to_owned()),
    ]);

    Ok(status(generator.rust(
        "listeners",
        &class.snake(),
        "listener",
        &replacements,
        console,
    )?))
}

/// Create a mailable and its view.
#[command("module:make-mail")]
pub async fn make_mail(
    /// The name, such as `WelcomeEmail`.
    name: String,
    module: Option<String>,
    /// The email's subject.
    #[arg(long)]
    subject: Option<String>,
    #[arg(long)] force: bool,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    let Some(generator) = Generator::new(module, force, &config, console).await? else {
        return Ok(1);
    };

    let class = name.studly();
    let mut replacements = generator.replacements(&class);
    replacements.extend([
        ("SUBJECT", subject.unwrap_or_else(|| class.headline())),
        ("VIEW", class.kebab()),
    ]);

    let created = generator.rust("mail", &class.snake(), "mail", &replacements, console)?
        && generator.file(
            &format!("resources/views/mail/{}.html", class.kebab()),
            "mail-view",
            &replacements,
            console,
        )?;

    Ok(status(created))
}

/// Create a notification.
#[command("module:make-notification")]
pub async fn make_notification(
    /// The name, such as `InvoicePaid`.
    name: String,
    module: Option<String>,
    #[arg(long)] force: bool,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    let Some(generator) = Generator::new(module, force, &config, console).await? else {
        return Ok(1);
    };

    let class = name.studly();
    let replacements = generator.with_user(generator.replacements(&class));
    if !generator.rust("notifications", &class.snake(), "notification", &replacements, console)? {
        return Ok(1);
    }

    console.note(
        "Next step",
        format!(
            "`{}` must implement `laravel::notification::ReceivesSms` to receive it.",
            config.user_model
        ),
    );

    Ok(0)
}

/// Create listeners for a model's `Created`, `Updated`, and `Deleted` events, the counterpart of an observer.
#[command("module:make-observer")]
pub async fn make_observer(
    /// The name, such as `PostObserver`.
    name: String,
    module: Option<String>,
    /// The model it observes. Defaults to the name without `Observer`.
    #[arg(long)]
    model: Option<String>,
    #[arg(long)] force: bool,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    let Some(generator) = Generator::new(module, force, &config, console).await? else {
        return Ok(1);
    };

    let class = name.studly();
    let model = model.unwrap_or_else(|| model_from(&class, "Observer"));
    let replacements = generator.with_model(generator.replacements(&class), &model);

    Ok(status(generator.rust(
        "observers",
        &class.snake(),
        "observer",
        &replacements,
        console,
    )?))
}

/// Create a policy for a model.
#[command("module:make-policy")]
pub async fn make_policy(
    /// The name, such as `PostPolicy`.
    name: String,
    module: Option<String>,
    /// The model it authorizes. Defaults to the name without `Policy`.
    #[arg(long)]
    model: Option<String>,
    #[arg(long)] force: bool,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    let Some(generator) = Generator::new(module, force, &config, console).await? else {
        return Ok(1);
    };

    let class = name.studly();
    let model = model.unwrap_or_else(|| model_from(&class, "Policy"));
    let replacements = generator.with_user(generator.with_model(generator.replacements(&class), &model));

    Ok(status(generator.rust(
        "policies",
        &class.snake(),
        "policy",
        &replacements,
        console,
    )?))
}

/// Create a repository for a model.
#[command("module:make-repository")]
pub async fn make_repository(
    /// The name, such as `PostRepository`.
    name: String,
    module: Option<String>,
    /// The model it queries. Defaults to the name without `Repository`.
    #[arg(long)]
    model: Option<String>,
    #[arg(long)] force: bool,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    let Some(generator) = Generator::new(module, force, &config, console).await? else {
        return Ok(1);
    };

    let class = name.studly();
    let model = model.unwrap_or_else(|| model_from(&class, "Repository"));
    let replacements = generator.with_model(generator.replacements(&class), &model);

    Ok(status(generator.rust(
        "repositories",
        &class.snake(),
        "repository",
        &replacements,
        console,
    )?))
}

/// Create a validated request input, filling a model's columns with `--model`.
#[command("module:make-request")]
pub async fn make_request(
    /// The name, such as `StorePost`.
    name: String,
    module: Option<String>,
    /// The model the input fills.
    #[arg(long)]
    model: Option<String>,
    #[arg(long)] force: bool,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    let Some(generator) = Generator::new(module, force, &config, console).await? else {
        return Ok(1);
    };

    let class = name.studly();
    let created = match model {
        Some(model) => request_for(&generator, &class, &model, &[], console)?,
        None => generator.rust(
            "http/requests",
            &class.snake(),
            "request",
            &generator.replacements(&class),
            console,
        )?,
    };

    Ok(status(created))
}

fn request_for(
    generator: &Generator<'_>,
    class: &str,
    model: &str,
    fields: &[Field],
    console: &mut Console,
) -> laravel::Result<bool> {
    let mut replacements = generator.with_model(generator.replacements(class), model);
    replacements.push(("REQUEST_FIELDS", fields.iter().map(Field::request).collect()));
    generator.rust("http/requests", &class.snake(), "request-model", &replacements, console)
}

/// Create a serializable view of a model for JSON responses, the counterpart of an API resource.
#[command("module:make-resource")]
pub async fn make_resource(
    /// The name, such as `PostResource`.
    name: String,
    module: Option<String>,
    /// The model it shapes. Defaults to the name without `Resource`.
    #[arg(long)]
    model: Option<String>,
    /// Also add a `collection` constructor.
    #[arg(short, long)]
    collection: bool,
    #[arg(long)] force: bool,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    let Some(generator) = Generator::new(module, force, &config, console).await? else {
        return Ok(1);
    };

    let class = name.studly();
    let model = model.unwrap_or_else(|| model_from(&class, "Resource"));
    let mut replacements = generator.with_model(generator.replacements(&class), &model);
    let collection = if collection {
        fill(&stub("resource-collection", &config), &replacements)
    } else {
        String::new()
    };
    replacements.push(("COLLECTION", collection));

    Ok(status(generator.rust(
        "http/resources",
        &class.snake(),
        "resource",
        &replacements,
        console,
    )?))
}

/// Create a validation rule.
#[command("module:make-rule")]
pub async fn make_rule(
    /// The name, such as `Uppercase`.
    name: String,
    module: Option<String>,
    /// Check empty values too.
    #[arg(long)]
    implicit: bool,
    #[arg(long)] force: bool,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    let Some(generator) = Generator::new(module, force, &config, console).await? else {
        return Ok(1);
    };

    let class = name.studly();
    let mut replacements = generator.replacements(&class);
    let implicit = if implicit {
        stub("rule-implicit", &config)
    } else {
        String::new()
    };
    replacements.push(("IMPLICIT", implicit));

    Ok(status(generator.rust(
        "rules",
        &class.snake(),
        "rule",
        &replacements,
        console,
    )?))
}

/// Create a query scope on a model.
#[command("module:make-scope")]
pub async fn make_scope(
    /// The name, such as `Published`.
    name: String,
    module: Option<String>,
    /// The model the scope belongs to.
    #[arg(long, required = true)]
    model: String,
    #[arg(long)] force: bool,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    let Some(generator) = Generator::new(module, force, &config, console).await? else {
        return Ok(1);
    };

    let class = name.studly();
    let replacements = generator.with_model(generator.replacements(&class), &model);
    let file = format!("{}_{}", model.snake(), class.snake());

    Ok(status(generator.rust(
        "scopes",
        &file,
        "scope",
        &replacements,
        console,
    )?))
}

/// Create a seeder, which the module's default seeder runs.
#[command("module:make-seed")]
pub async fn make_seed(
    /// The name, such as `PostsSeeder`.
    name: String,
    module: Option<String>,
    #[arg(long)] force: bool,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    let Some(generator) = Generator::new(module, force, &config, console).await? else {
        return Ok(1);
    };

    Ok(status(seeder(&generator, &name.studly(), console)?))
}

fn seeder(generator: &Generator<'_>, class: &str, console: &mut Console) -> laravel::Result<bool> {
    let function = class.snake();
    let replacements = generator.replacements(class);
    if !generator.file(
        &format!("database/seeders/{function}.rs"),
        "seeder",
        &replacements,
        console,
    )? {
        return Ok(false);
    }

    let module = &generator.module;
    append(
        &module.join("database/seeders/mod.rs"),
        &format!("mod {function};\npub use {function}::*;\n"),
    )?;
    insert_after(
        &module.join("database/seeders/mod.rs"),
        &format!("pub async fn {}() -> laravel::Result<()> {{\n", module.crate_name()),
        &format!("    {function}().await?;\n"),
    )?;

    Ok(true)
}

/// Create a test: an HTTP feature test, or with `--unit` a plain one.
#[command("module:make-test")]
pub async fn make_test(
    /// The name, such as `PostsTest`.
    name: String,
    module: Option<String>,
    /// Create a unit test, which doesn't boot the application.
    #[arg(long)]
    unit: bool,
    #[arg(long)] force: bool,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    let Some(generator) = Generator::new(module, force, &config, console).await? else {
        return Ok(1);
    };

    let file = name.snake();
    let replacements = generator.replacements(&name.studly());
    let stub_name = if unit { "test-unit" } else { "test-feature" };

    Ok(status(generator.file(
        &format!("tests/{file}.rs"),
        stub_name,
        &replacements,
        console,
    )?))
}

/// Create a service provider that the module's main provider registers.
#[command("module:make-provider")]
pub async fn make_provider(
    /// The name, such as `BillingServiceProvider`.
    name: String,
    module: Option<String>,
    #[arg(long)] force: bool,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    let Some(generator) = Generator::new(module, force, &config, console).await? else {
        return Ok(1);
    };

    Ok(status(provider(&generator, &name.studly(), console)?))
}

/// Create a provider for registering event listeners by hand.
#[command("module:make-event-provider")]
pub async fn make_event_provider(
    /// The module's name.
    module: Option<String>,
    #[arg(long)] force: bool,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    let Some(generator) = Generator::new(module, force, &config, console).await? else {
        return Ok(1);
    };

    Ok(status(provider(&generator, "EventServiceProvider", console)?))
}

fn provider(generator: &Generator<'_>, class: &str, console: &mut Console) -> laravel::Result<bool> {
    let replacements = generator.replacements(class);
    if !generator.rust("providers", &class.snake(), "provider", &replacements, console)? {
        return Ok(false);
    }

    register_line(&generator.module, &format!("providers::{class}.register(app);"))?;
    Ok(true)
}

/// Create the module's config section and its `.env.example` settings.
#[command("module:make-config")]
pub async fn make_config(
    /// The module's name.
    module: Option<String>,
    #[arg(long)] force: bool,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    let Some(generator) = Generator::new(module, force, &config, console).await? else {
        return Ok(1);
    };

    let class = format!("{}Config", generator.module.name);
    let mut replacements = generator.replacements(&class);
    replacements.push(("ENV_PREFIX", generator.module.crate_name().to_uppercase()));

    let path = generator.module.join("src/config.rs");
    if !create(&path, &fill(&stub("config", &config), &replacements), force, console)? {
        return Ok(1);
    }
    declare_mod(&generator.module.join("src/lib.rs"), "config")?;
    append(
        &generator.module.join(".env.example"),
        &fill(&stub("config-env", &config), &replacements),
    )?;

    Ok(0)
}

/// Add routes to a module that was made with `--plain`.
#[command("module:route-provider")]
pub async fn route_provider(
    /// The module's name.
    module: Option<String>,
    #[arg(long)] force: bool,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    let Some(generator) = Generator::new(module, force, &config, console).await? else {
        return Ok(1);
    };

    let module = &generator.module;
    let replacements = generator.replacements(&module.name);
    if !generator.file("src/routes.rs", "module/routes-web", &replacements, console)? {
        return Ok(1);
    }

    generator.file(
        "src/http/handlers/home.rs",
        "module/home-handler",
        &replacements,
        console,
    )?;
    generator.file(
        "resources/js/pages/Home.tsx",
        "module/home-page",
        &replacements,
        console,
    )?;
    append(&module.join("src/http/handlers/mod.rs"), "pub mod home;\n")?;
    append(&module.join("src/http/mod.rs"), "pub mod handlers;\n")?;
    declare_mod(&module.join("src/lib.rs"), "http")?;
    declare_mod(&module.join("src/lib.rs"), "routes")?;
    register_line(module, "app.routing().web(routes::web);")?;

    Ok(0)
}

/// Create a React component.
#[command("module:make-component")]
pub async fn make_component(
    /// The name, such as `StatusBadge`.
    name: String,
    module: Option<String>,
    #[arg(long)] force: bool,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    inertia_file(name, module, force, "components", "component", console, &config).await
}

/// Create an Inertia page, rendered as `"<Module>::<Name>"`.
#[command("module:make-inertia-page")]
pub async fn make_inertia_page(
    /// The page's name, such as `Posts/Index`.
    name: String,
    module: Option<String>,
    #[arg(long)] force: bool,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    inertia_file(name, module, force, "pages", "inertia-page", console, &config).await
}

/// Create a React component for the module's Inertia pages.
#[command("module:make-inertia-component")]
pub async fn make_inertia_component(
    /// The name, such as `PostCard`.
    name: String,
    module: Option<String>,
    #[arg(long)] force: bool,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    inertia_file(name, module, force, "components", "inertia-component", console, &config).await
}

async fn inertia_file(
    name: String,
    module: Option<String>,
    force: bool,
    folder: &str,
    stub_name: &str,
    console: &mut Console,
    config: &ModulesConfig,
) -> laravel::Result<u8> {
    let Some(generator) = Generator::new(module, force, config, console).await? else {
        return Ok(1);
    };

    let path: Vec<String> = name.split('/').map(Str::studly).collect();
    let class = path.last().cloned().unwrap_or_default();
    let replacements = generator.replacements(&class);

    Ok(status(generator.file(
        &format!("resources/js/{folder}/{}.tsx", path.join("/")),
        stub_name,
        &replacements,
        console,
    )?))
}

/// Create a MiniJinja view, rendered as `"<module>::<name>"`.
#[command("module:make-view")]
pub async fn make_view(
    /// The view's name, such as `posts.index`.
    name: String,
    module: Option<String>,
    #[arg(long)] force: bool,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    let Some(generator) = Generator::new(module, force, &config, console).await? else {
        return Ok(1);
    };

    let file = name.replace('.', "/");
    let mut replacements = generator.replacements(&name.studly());
    set(
        &mut replacements,
        "TITLE",
        name.rsplit('.').next().unwrap_or(&name).headline(),
    );

    Ok(status(generator.file(
        &format!("resources/views/{file}.html"),
        "view",
        &replacements,
        console,
    )?))
}

/// Create a MiniJinja partial for the module's views, the counterpart of a component view.
#[command("module:make-component-view")]
pub async fn make_component_view(
    /// The name, such as `alert`.
    name: String,
    module: Option<String>,
    #[arg(long)] force: bool,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    let Some(generator) = Generator::new(module, force, &config, console).await? else {
        return Ok(1);
    };

    let class = name.studly();
    let replacements = generator.replacements(&class);

    Ok(status(generator.file(
        &format!("resources/views/components/{}.html", class.kebab()),
        "component-view",
        &replacements,
        console,
    )?))
}

/// Create a migration.
#[command("module:make-migration")]
pub async fn make_migration(
    /// What the migration does, such as `create_posts_table`.
    name: String,
    module: Option<String>,
    /// The table to create.
    #[arg(long, value_name = "TABLE")]
    create: Option<String>,
    /// The table to change.
    #[arg(long, value_name = "TABLE")]
    table: Option<String>,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    let Some(generator) = Generator::new(module, false, &config, console).await? else {
        return Ok(1);
    };

    create_migration(&generator, &name.snake(), create, table, &[], console)?;

    Ok(0)
}

fn create_migration(
    generator: &Generator<'_>,
    name: &str,
    create: Option<String>,
    table: Option<String>,
    fields: &[Field],
    console: &mut Console,
) -> laravel::Result<()> {
    let inferred_create = name
        .strip_prefix("create_")
        .map(|table| table.trim_end_matches("_table").to_owned());
    let inferred_table = name
        .rsplit_once("_to_")
        .or_else(|| name.rsplit_once("_from_"))
        .or_else(|| name.rsplit_once("_in_"))
        .map(|(_, table)| table.trim_end_matches("_table").to_owned());

    let (stub_name, table) = match (create.or(inferred_create), table.or(inferred_table)) {
        (Some(table), _) => ("migration/create", table),
        (None, Some(table)) => ("migration/alter", table),
        (None, None) => ("migration/plain", String::new()),
    };

    let replacements = vec![
        ("TABLE", table),
        ("COLUMNS", fields.iter().map(Field::column).collect()),
    ];
    let timestamp = laravel::now().format("%Y_%m_%d_%H%M%S");
    let path = generator
        .module
        .join(format!("database/migrations/{timestamp}_{name}.rs"));

    create_file(&path, &fill(&stub(stub_name, generator.config), &replacements), console)
}

fn create_file(path: &Path, contents: &str, console: &mut Console) -> laravel::Result<()> {
    create(path, contents, false, console).map(|_| ())
}

/// Create a resource handler: Inertia pages by default, JSON with `--api`, one action with `--plain`.
#[command("module:make-handler")]
#[allow(clippy::too_many_arguments)]
pub async fn make_handler(
    /// The resource's name, such as `Posts`.
    name: String,
    module: Option<String>,
    /// Create a single `show` action instead of a resource.
    #[arg(short, long)]
    plain: bool,
    /// Create an API resource with JSON responses.
    #[arg(long)]
    api: bool,
    /// Bind the handler to this model, with a validated request input.
    #[arg(long)]
    model: Option<String>,
    #[arg(long)] force: bool,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    handler_command(name, module, plain, api, model, force, console, &config).await
}

/// Create a resource handler; nwidart's name for `module:make-handler`.
#[command("module:make-controller")]
#[allow(clippy::too_many_arguments)]
pub async fn make_controller(
    /// The resource's name, such as `Posts`.
    name: String,
    module: Option<String>,
    /// Create a single `show` action instead of a resource.
    #[arg(short, long)]
    plain: bool,
    /// Create an API resource with JSON responses.
    #[arg(long)]
    api: bool,
    /// Bind the handler to this model, with a validated request input.
    #[arg(long)]
    model: Option<String>,
    #[arg(long)] force: bool,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    handler_command(name, module, plain, api, model, force, console, &config).await
}

#[allow(clippy::too_many_arguments)]
async fn handler_command(
    name: String,
    module: Option<String>,
    plain: bool,
    api: bool,
    model: Option<String>,
    force: bool,
    console: &mut Console,
    config: &ModulesConfig,
) -> laravel::Result<u8> {
    let Some(generator) = Generator::new(module, force, config, console).await? else {
        return Ok(1);
    };

    let kind = match (plain, api) {
        (true, _) => HandlerKind::Plain,
        (_, true) => HandlerKind::Api,
        _ => HandlerKind::Web,
    };

    if kind == HandlerKind::Web
        && let Some(model) = &model
    {
        let request = format!("{}Request", model.studly());
        let path = generator
            .module
            .join(format!("src/http/requests/{}.rs", request.snake()));
        if !path.exists() {
            request_for(&generator, &request, model, &[], console)?;
        }
    }

    Ok(status(handler(
        &generator,
        &name.studly(),
        kind,
        model.as_deref(),
        console,
    )?))
}

#[derive(Clone, Copy, PartialEq)]
enum HandlerKind {
    Web,
    Api,
    Plain,
}

fn handler(
    generator: &Generator<'_>,
    class: &str,
    kind: HandlerKind,
    model: Option<&str>,
    console: &mut Console,
) -> laravel::Result<bool> {
    let module = &generator.module;
    let routes = module.join("src/routes.rs");
    if !routes.exists() {
        console.error(format!(
            "`{}` has no routes. Add them with `module:route-provider`.",
            module.name
        ));
        return Ok(false);
    }

    let file = class.snake();
    let (stub_name, mut replacements) = match (kind, model) {
        (HandlerKind::Plain, _) => ("handler-plain", generator.replacements(class)),
        (HandlerKind::Api, _) => ("handler-api", generator.replacements(class)),
        (HandlerKind::Web, Some(model)) if file.singular() == model.snake() => (
            "handler-model",
            generator.with_model(generator.replacements(class), model),
        ),
        (HandlerKind::Web, Some(model)) => (
            "handler-model-lookup",
            generator.with_model(generator.replacements(class), model),
        ),
        (HandlerKind::Web, None) => ("handler", generator.replacements(class)),
    };
    replacements.push(("HANDLER", file.clone()));
    // `resource!` names the route parameter after the resource, and models bind by that name.
    replacements.push(("PARAM", file.singular()));
    replacements.push(("PARAMS", file.clone()));

    let path = module.join(format!("src/http/handlers/{file}.rs"));
    if !create(
        &path,
        &fill(&stub(stub_name, generator.config), &replacements),
        generator.force,
        console,
    )? {
        return Ok(false);
    }
    declare_mod(&module.join("src/lib.rs"), "http")?;
    append(&module.join("src/http/mod.rs"), "pub mod handlers;\n")?;
    append(&module.join("src/http/handlers/mod.rs"), &format!("pub mod {file};\n"))?;

    let pages: &[&str] = match kind {
        HandlerKind::Web => &["Index", "Create", "Show", "Edit"],
        HandlerKind::Plain => &[""],
        HandlerKind::Api => &[],
    };
    for page in pages {
        let (path, title) = if page.is_empty() {
            (format!("resources/js/pages/{class}.tsx"), class.headline())
        } else {
            (
                format!("resources/js/pages/{class}/{page}.tsx"),
                format!("{} {page}", class.headline()),
            )
        };
        let mut replacements = generator.replacements(if page.is_empty() { class } else { page });
        set(&mut replacements, "TITLE", title);
        let contents = fill(&stub("inertia-page", generator.config), &replacements);
        create(&module.join(path), &contents, generator.force, console)?;
    }

    add_route(module, &file, kind, console)?;

    Ok(true)
}

/// Register a new handler's routes in the module's `routes.rs`.
fn add_route(module: &Local, handler: &str, kind: HandlerKind, console: &mut Console) -> laravel::Result<()> {
    let routes = module.join("src/routes.rs");
    let source = fs::read_to_string(&routes)?;
    let (function, route) = match kind {
        HandlerKind::Web => ("web", format!("resource!({handler});")),
        HandlerKind::Api => (
            "api",
            format!("resource!({handler}).except([Action::Create, Action::Edit]);"),
        ),
        HandlerKind::Plain => ("web", format!("route.get(\"/{}\", {handler}::show);", handler.kebab())),
    };

    let group = format!(
        "pub fn {function}(route: &mut Router) {{\n    route.prefix(\"/{}\").group(|route| {{\n",
        module.name.kebab()
    );
    if !source.contains(&group) {
        console.warn(format!("Add the route to `{}` yourself: {route}", routes.display()));
        return Ok(());
    }

    insert_after(&routes, &group, &format!("        {route}\n"))?;
    insert_after(
        &routes,
        "use laravel::prelude::*;\n",
        &format!("use crate::http::handlers::{handler};\n"),
    )?;
    if kind != HandlerKind::Plain {
        import_resource(&routes, kind == HandlerKind::Api)?;
    }

    console.success(format!("Added the route to `{}`.", routes.display()));
    Ok(())
}

/// Import `resource!`, and `Action` for API resources, merging with an existing import.
fn import_resource(routes: &Path, action: bool) -> laravel::Result<()> {
    const BOTH: &str = "use laravel::routing::{Action, resource};\n";
    const RESOURCE: &str = "use laravel::routing::resource;\n";

    let source = fs::read_to_string(routes)?;
    if source.contains(BOTH) || (!action && source.contains(RESOURCE)) {
        return Ok(());
    }
    if source.contains(RESOURCE) {
        fs::write(routes, source.replace(RESOURCE, BOTH))?;
        return Ok(());
    }

    insert_after(
        routes,
        "use laravel::prelude::*;\n",
        if action { BOTH } else { RESOURCE },
    )
}

/// A column given to `module:make-model --fillable`, as `name` or `name:type`.
struct Field {
    name: String,
    kind: String,
}

impl Field {
    fn parse(fields: &str) -> Vec<Self> {
        fields
            .split(',')
            .map(str::trim)
            .filter(|field| !field.is_empty())
            .map(|field| {
                let (name, kind) = field.split_once(':').unwrap_or((field, "string"));
                Self {
                    name: name.snake(),
                    kind: kind.to_lowercase(),
                }
            })
            .collect()
    }

    fn rust_type(&self) -> &'static str {
        match self.kind.as_str() {
            "integer" | "int" => "i64",
            "boolean" | "bool" => "bool",
            _ => "String",
        }
    }

    fn model(&self) -> String {
        format!("    pub {}: {},\n", self.name, self.rust_type())
    }

    fn column(&self) -> String {
        let method = match self.kind.as_str() {
            "text" => "text",
            "integer" | "int" => "big_integer",
            "boolean" | "bool" => "boolean",
            _ => "string",
        };
        format!("            table.{method}(\"{}\");\n", self.name)
    }

    fn fake(&self) -> String {
        let value = match self.kind.as_str() {
            "text" => "fake.paragraph()",
            "integer" | "int" => "0",
            "boolean" | "bool" => "false",
            _ => "fake.sentence()",
        };
        format!("\n            {}: {value},", self.name)
    }

    fn request(&self) -> String {
        let rules = match self.rust_type() {
            "String" if self.kind == "text" => "required",
            "String" => "required, max_length(255)",
            _ => "required",
        };
        format!(
            "    #[validate({rules})]\n    pub {}: {},\n",
            self.name,
            self.rust_type()
        )
    }
}

/// Create a model and its factory, and optionally its migration, handler, seeder, request, policy, and resource.
#[command("module:make-model")]
#[allow(clippy::too_many_arguments, clippy::fn_params_excessive_bools)]
pub async fn make_model(
    /// The model's name, such as `Post`.
    name: String,
    module: Option<String>,
    /// Comma-separated columns, each `name` or `name:type` (string, text, integer, boolean).
    #[arg(long, value_name = "COLUMNS")]
    fillable: Option<String>,
    /// Also create a migration.
    #[arg(short, long)]
    migration: bool,
    /// Also create a resource handler and its pages.
    #[arg(short = 'c', long = "controller")]
    controller: bool,
    /// The factory is always created beside the model; accepted for compatibility.
    #[arg(short, long)]
    factory: bool,
    /// Also create a seeder.
    #[arg(short, long)]
    seed: bool,
    /// Also create a validated request input.
    #[arg(short, long)]
    request: bool,
    /// Also create a policy.
    #[arg(short, long)]
    policy: bool,
    /// Also create an API resource.
    #[arg(short = 'R', long)]
    resource: bool,
    /// Create everything: migration, handler, seeder, request, policy, and resource.
    #[arg(short, long)]
    all: bool,
    #[arg(long)] force: bool,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    let _ = factory;
    let Some(generator) = Generator::new(module, force, &config, console).await? else {
        return Ok(1);
    };

    let class = name.studly();
    let fields = fillable.as_deref().map(Field::parse).unwrap_or_default();

    let mut replacements = generator.replacements(&class);
    replacements.extend([
        ("FIELDS", fields.iter().map(Field::model).collect()),
        (
            "FACTORY_FIELDS",
            if fields.is_empty() {
                String::new()
            } else {
                fields.iter().map(Field::fake).collect::<String>() + "\n        "
            },
        ),
        (
            "FAKE",
            if fields.iter().any(|field| field.fake().contains("fake.")) {
                "fake"
            } else {
                "_fake"
            }
            .to_owned(),
        ),
    ]);

    let path = generator.module.join(format!("src/models/{}.rs", class.snake()));
    if !create(&path, &fill(&stub("model", &config), &replacements), force, console)? {
        return Ok(1);
    }
    append(
        &generator.module.join("src/models/mod.rs"),
        &format!(
            "mod {file};\npub use {file}::{{{class}, {class}Factory}};\n",
            file = class.snake()
        ),
    )?;

    let plural = class.plural();
    if migration || all {
        create_migration(
            &generator,
            &format!("create_{}_table", class.snake().plural()),
            None,
            None,
            &fields,
            console,
        )?;
    }
    if request || controller || all {
        request_for(&generator, &format!("{class}Request"), &class, &fields, console)?;
    }
    if controller || all {
        handler(&generator, &plural, HandlerKind::Web, Some(&class), console)?;
    }
    if seed || all {
        seeder(&generator, &format!("{plural}Seeder"), console)?;
    }
    if policy || all {
        let replacements =
            generator.with_user(generator.with_model(generator.replacements(&format!("{class}Policy")), &class));
        generator.rust(
            "policies",
            &format!("{}_policy", class.snake()),
            "policy",
            &replacements,
            console,
        )?;
    }
    if resource || all {
        let mut replacements = generator.with_model(generator.replacements(&format!("{class}Resource")), &class);
        replacements.push(("COLLECTION", fill(&stub("resource-collection", &config), &replacements)));
        generator.rust(
            "http/resources",
            &format!("{}_resource", class.snake()),
            "resource",
            &replacements,
            console,
        )?;
    }

    Ok(0)
}

/// Add a factory to a model that doesn't have one.
#[command("module:make-factory")]
pub async fn make_factory(
    /// The model's name, such as `Post`.
    name: String,
    module: Option<String>,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    let Some(generator) = Generator::new(module, false, &config, console).await? else {
        return Ok(1);
    };

    let class = name.studly();
    let path = generator.module.join(format!("src/models/{}.rs", class.snake()));
    let Ok(source) = fs::read_to_string(&path) else {
        console.error(format!("`{}` does not exist. Create the model first.", path.display()));
        return Ok(1);
    };
    if source.contains("factory(") {
        console.error(format!("`{class}` already has a factory."));
        return Ok(1);
    }

    let replacements = generator.with_model(generator.replacements(&class), &class);
    append(&path, &fill(&stub("factory", &config), &replacements))?;
    console.success(format!("Added `{class}Factory` to `{}`.", path.display()));

    Ok(0)
}
