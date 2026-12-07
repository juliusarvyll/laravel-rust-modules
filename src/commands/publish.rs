use std::fs;
use std::path::Path;

use laravel::config::Section;
use laravel::console::{Console, command};

use crate::config::ModulesConfig;
use crate::support::{STUBS, append, migration_files, resolve_many, write};

/// Copy the `public/` assets of modules, or of every module, to `public/vendor/<module>/`.
///
/// Published files take precedence over the module's own, so you may customize them.
#[command("module:publish")]
pub async fn publish(
    /// The modules' names.
    names: Vec<String>,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    let Some(modules) = resolve_many(&names, &config, console)? else {
        return Ok(1);
    };

    for module in modules {
        let target = Path::new(&config.assets_path).join(module.lower_name());
        let copied = copy_dir(&module.join("public"), &target)?;
        console.success(format!(
            "Published {copied} file(s) of `{}` to `{}`.",
            module.name,
            target.display()
        ));
    }

    Ok(0)
}

/// Move the migrations of modules, or of every module, into the application's `database/migrations`.
#[command("module:publish-migration")]
pub async fn publish_migration(
    /// The modules' names.
    names: Vec<String>,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    let Some(modules) = resolve_many(&names, &config, console)? else {
        return Ok(1);
    };

    let target = Path::new("database/migrations");
    for module in modules {
        for path in migration_files(&module)? {
            let Some(file) = path.file_name() else { continue };
            fs::rename(&path, target.join(file))?;
            console.success(format!("Moved `{}` to `{}`.", path.display(), target.display()));
        }
    }

    console.info("The application now owns these migrations. Rebuild before migrating.");

    Ok(0)
}

/// Add the settings of modules, or of every module, from their `.env.example` to the application's.
#[command("module:publish-config")]
pub async fn publish_config(
    /// The modules' names.
    names: Vec<String>,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<u8> {
    let Some(modules) = resolve_many(&names, &config, console)? else {
        return Ok(1);
    };

    for module in modules {
        let Ok(settings) = fs::read_to_string(module.join(".env.example")) else {
            console.info(format!(
                "`{}` has no settings. Create them with `module:make-config`.",
                module.name
            ));
            continue;
        };

        let existing = fs::read_to_string(".env.example").unwrap_or_default();
        let missing: String = settings
            .lines()
            .filter(|line| {
                line.split_once('=')
                    .is_some_and(|(key, _)| !existing.lines().any(|line| line.starts_with(&format!("{key}="))))
            })
            .map(|line| format!("{line}\n"))
            .collect();

        if missing.is_empty() {
            console.info(format!("`.env.example` already has the settings of `{}`.", module.name));
            continue;
        }

        append(Path::new(".env.example"), &format!("\n{missing}"))?;
        console.success(format!("Added the settings of `{}` to `.env.example`.", module.name));
    }

    Ok(0)
}

/// Copy the generator stubs into the application so you can customize them.
#[command("module:publish-stubs")]
pub async fn publish_stubs(
    /// Overwrite stubs that were already published.
    #[arg(long)]
    force: bool,
    console: &mut Console,
    config: Section<ModulesConfig>,
) -> laravel::Result<()> {
    let mut published = 0;
    for (name, contents) in STUBS {
        let path = Path::new(&config.stubs_path).join(format!("{name}.stub"));
        if path.exists() && !force {
            continue;
        }
        write(&path, contents)?;
        published += 1;
    }

    console.success(format!("Published {published} stub(s) to `{}`.", config.stubs_path));

    Ok(())
}

fn copy_dir(from: &Path, to: &Path) -> laravel::Result<usize> {
    let Ok(entries) = fs::read_dir(from) else {
        return Ok(0);
    };

    let mut copied = 0;
    for entry in entries {
        let path = entry?.path();
        let Some(name) = path.file_name() else { continue };
        if name == ".gitkeep" {
            continue;
        }

        if path.is_dir() {
            copied += copy_dir(&path, &to.join(name))?;
        } else {
            fs::create_dir_all(to)?;
            fs::copy(&path, to.join(name))?;
            copied += 1;
        }
    }

    Ok(copied)
}
