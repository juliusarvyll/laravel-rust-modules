use std::fs;
use std::process::Command;

use laravel::config::Section;
use laravel::console::{Console, command};
use laravel::db;

use crate::ONLY_ENV;
use crate::config::ModulesConfig;
use crate::support::{Local, migration_files, migration_name, resolve_many};

/// Run the pending migrations of modules, or of every module.
#[command("module:migrate")]
pub async fn migrate(
    /// The modules' names.
    names: Vec<String>,
    /// The database connection to use.
    #[arg(long, value_name = "CONNECTION")]
    database: Option<String>,
    /// Run without asking for confirmation in production.
    #[arg(long)]
    force: bool,
    /// Run the modules' seeders afterwards.
    #[arg(long)]
    seed: bool,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    let Some(modules) = resolve_many(&names, &config, console)? else {
        return Ok(1);
    };

    let mut args = vec!["migrate".to_owned()];
    push_common(&mut args, database.as_deref(), force);
    if !run(&args, &modules, &names)? {
        return Ok(1);
    }

    if seed {
        return seed_modules(&modules, None, database.as_deref(), force);
    }

    Ok(0)
}

/// List the migrations of modules, or of every module, and whether each has run.
#[command("module:migrate-status")]
pub async fn status(
    /// The modules' names.
    names: Vec<String>,
    /// The database connection to use.
    #[arg(long, value_name = "CONNECTION")]
    database: Option<String>,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    let Some(modules) = resolve_many(&names, &config, console)? else {
        return Ok(1);
    };

    let mut args = vec!["migrate:status".to_owned()];
    push_common(&mut args, database.as_deref(), false);

    let output = command(&args, &modules, &names)?.output()?;
    let report = String::from_utf8_lossy(&output.stdout);
    for line in report.lines().filter(|line| !line.ends_with("ran, not registered")) {
        console.line(line);
    }
    let errors = String::from_utf8_lossy(&output.stderr);
    if !errors.trim().is_empty() {
        console.error(errors.trim_end());
    }

    Ok(if output.status.success() { 0 } else { 1 })
}

/// Seed modules, or every module.
#[command("module:seed")]
pub async fn seed(
    /// The modules' names.
    names: Vec<String>,
    /// Run this seeder instead of each module's default one.
    #[arg(long, value_name = "SEEDER")]
    class: Option<String>,
    /// The database connection to use.
    #[arg(long, value_name = "CONNECTION")]
    database: Option<String>,
    /// Run without asking for confirmation in production.
    #[arg(long)]
    force: bool,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    let Some(modules) = resolve_many(&names, &config, console)? else {
        return Ok(1);
    };

    seed_modules(&modules, class.as_deref(), database.as_deref(), force)
}

/// Undo the last batch of migrations of modules, or of every module.
#[command("module:migrate-rollback")]
pub async fn rollback(
    /// The modules' names.
    names: Vec<String>,
    /// Undo only this migration, given by its file name.
    #[arg(long, value_name = "MIGRATION")]
    subpath: Option<String>,
    /// Forget migrations that can't be undone, instead of stopping.
    #[arg(long)]
    force: bool,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    let Some(modules) = resolve_many(&names, &config, console)? else {
        return Ok(1);
    };

    let ran = ran().await?;
    let mut targets = ran_module_migrations(&modules, &ran)?;

    if let Some(subpath) = subpath {
        let subpath = subpath.trim_end_matches(".rs");
        targets.retain(|target| target.name == subpath);
    } else if let Some(last) = targets.iter().map(|target| target.batch).max() {
        targets.retain(|target| target.batch == last);
    }

    undo(targets, force, console).await
}

/// Undo every migration of modules, or of every module.
#[command("module:migrate-reset")]
pub async fn reset(
    /// The modules' names.
    names: Vec<String>,
    /// Forget migrations that can't be undone, instead of stopping.
    #[arg(long)]
    force: bool,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    let Some(modules) = resolve_many(&names, &config, console)? else {
        return Ok(1);
    };

    let targets = ran_module_migrations(&modules, &ran().await?)?;
    undo(targets, force, console).await
}

/// Undo and rerun every migration of modules, or of every module.
#[command("module:migrate-refresh")]
pub async fn refresh(
    /// The modules' names.
    names: Vec<String>,
    /// Forget migrations that can't be undone, instead of stopping.
    #[arg(long)]
    force: bool,
    /// Run the modules' seeders afterwards.
    #[arg(long)]
    seed: bool,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    rebuild(names, force, seed, console, &config).await
}

/// Drop the tables of modules, or of every module, and run their migrations again.
#[command("module:migrate-fresh")]
pub async fn fresh(
    /// The modules' names.
    names: Vec<String>,
    /// Forget migrations that can't be undone, instead of stopping.
    #[arg(long)]
    force: bool,
    /// Run the modules' seeders afterwards.
    #[arg(long)]
    seed: bool,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    rebuild(names, force, seed, console, &config).await
}

async fn rebuild(
    names: Vec<String>,
    force: bool,
    seed: bool,
    console: &mut Console,
    config: &ModulesConfig,
) -> laravel::Result<u8> {
    let Some(modules) = resolve_many(&names, config, console)? else {
        return Ok(1);
    };

    let targets = ran_module_migrations(&modules, &ran().await?)?;
    if undo(targets, force, console).await? != 0 {
        return Ok(1);
    }

    if !run(&["migrate".to_owned()], &modules, &names)? {
        return Ok(1);
    }

    if seed {
        return seed_modules(&modules, None, None, false);
    }

    Ok(0)
}

#[derive(Debug, db::FromRow)]
struct Ran {
    migration: String,
    batch: i64,
}

async fn ran() -> laravel::Result<Vec<Ran>> {
    let connection = db::default_connection()?;
    if !connection.schema().has_table("migrations").await? {
        return Ok(Vec::new());
    }

    db::query!("SELECT migration, batch FROM migrations")
        .select_as::<Ran>()
        .await
}

struct Target {
    name: String,
    batch: i64,
    source: String,
}

/// The modules' migrations that have run, newest first.
fn ran_module_migrations(modules: &[Local], ran: &[Ran]) -> laravel::Result<Vec<Target>> {
    let mut targets = Vec::new();

    for module in modules {
        for path in migration_files(module)? {
            let name = migration_name(&path);
            if let Some(ran) = ran.iter().find(|ran| ran.migration == name) {
                targets.push(Target {
                    name,
                    batch: ran.batch,
                    source: fs::read_to_string(&path)?,
                });
            }
        }
    }
    targets.sort_by(|a, b| b.batch.cmp(&a.batch).then_with(|| b.name.cmp(&a.name)));

    Ok(targets)
}

/// Undo migrations by dropping the tables they created and forgetting that they ran.
///
/// Migrations have no `down` step, so only migrations that just create tables can be undone.
async fn undo(targets: Vec<Target>, force: bool, console: &mut Console) -> laravel::Result<u8> {
    if targets.is_empty() {
        console.info("Nothing to undo.");
        return Ok(0);
    }

    let irreversible: Vec<_> = targets.iter().filter(|target| !is_reversible(&target.source)).collect();
    if !irreversible.is_empty() && !force {
        for target in &irreversible {
            console.error(format!(
                "`{}` changes existing tables or runs SQL, so it can't be undone.",
                target.name
            ));
        }
        console.info("Write a new migration to reverse it, or pass `--force` to forget it without undoing it.");
        return Ok(1);
    }

    let connection = db::default_connection()?;
    for target in targets {
        console.step(format!("Undoing `{}`...", target.name));

        if is_reversible(&target.source) {
            for table in created_tables(&target.source).into_iter().rev() {
                connection.schema().drop_if_exists(&table).await?;
            }
        }

        let name = target.name;
        db::query!("DELETE FROM migrations WHERE migration = {name}")
            .delete()
            .await?;
    }

    console.success("Done.");

    Ok(0)
}

/// Whether undoing a migration needs nothing beyond dropping the tables it created.
fn is_reversible(source: &str) -> bool {
    ![
        ".alter(",
        ".rename(",
        ".drop(",
        ".drop_if_exists(",
        "query!",
        ".statement(",
    ]
    .iter()
    .any(|call| source.contains(call))
}

fn created_tables(source: &str) -> Vec<String> {
    source
        .split(".create(\"")
        .skip(1)
        .filter_map(|rest| rest.split_once('"').map(|(table, _)| table.to_owned()))
        .collect()
}

fn seed_modules(modules: &[Local], class: Option<&str>, database: Option<&str>, force: bool) -> laravel::Result<u8> {
    let seeders: Vec<String> = match class {
        Some(class) => vec![class.to_owned()],
        None => modules.iter().map(Local::crate_name).collect(),
    };

    for seeder in seeders {
        let mut args = vec!["db:seed".to_owned(), seeder];
        push_common(&mut args, database, force);
        if !run(&args, modules, &[])? {
            return Ok(1);
        }
    }

    Ok(0)
}

fn push_common(args: &mut Vec<String>, database: Option<&str>, force: bool) {
    if let Some(database) = database {
        args.extend(["--database".to_owned(), database.to_owned()]);
    }
    if force {
        args.push("--force".to_owned());
    }
}

/// Run one of the application's own commands, seeing only the given modules' migrations.
fn run(args: &[String], modules: &[Local], names: &[String]) -> laravel::Result<bool> {
    Ok(command(args, modules, names)?.status()?.success())
}

fn command(args: &[String], modules: &[Local], names: &[String]) -> laravel::Result<Command> {
    let only = if names.is_empty() {
        "*".to_owned()
    } else {
        modules.iter().map(Local::lower_name).collect::<Vec<_>>().join(",")
    };

    let mut command = Command::new(std::env::current_exe()?);
    command.args(args).env(ONLY_ENV, only);

    Ok(command)
}
