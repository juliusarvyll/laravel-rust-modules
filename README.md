# laravel-rust-modules

Modular applications for Laravel for Rust, ported from [`nwidart/laravel-modules`](https://laravelmodules.com).

Each module is a Cargo crate in `Modules/<Name>/` with its own service provider, routes, handlers, models, migrations, seeders, views, Inertia pages, assets, config, and tests. The application lists its modules in `src/modules.rs` with the `modules!` macro, and loads the enabled ones in `priority` order.

```
Modules/Blog/
├── Cargo.toml              # the module's crate
├── module.json             # name, alias, description, keywords, priority, requires
├── build.rs
├── database/migrations/
├── database/seeders/mod.rs # `blog` seeder, run by `module:seed Blog`
├── public/                 # served at /vendor/blog/...
├── resources/js/pages/     # rendered as "Blog::Home"
├── resources/views/        # rendered as "blog::index"
├── src/lib.rs              # BlogServiceProvider
├── src/routes.rs           # /blog and /api/blog
└── tests/
```

## Installation

Add the package to a [Laravel for Rust](https://laravel.com/rust/docs) application:

```shell
cargo add laravel-rust-modules --git https://github.com/juliusarvyll/laravel-rust-modules
```

Then make five one-time changes.

**1. `Cargo.toml`**: make the application a workspace that includes `Modules/*`, share the dependencies that modules use, and add the marker line that `module:make` writes after:

```toml
[workspace]
members = ["Modules/*"]

[workspace.dependencies]
laravel-rust = { version = "0.2", features = ["database-sqlite"] }  # your app's features
serde = { version = "1", features = ["derive"] }
serde_json = "1"
thiserror = "2"

[dependencies]
laravel-rust.workspace = true
laravel-rust-modules = { git = "https://github.com/juliusarvyll/laravel-rust-modules" }
# ...your other dependencies, with serde, serde_json, and thiserror as `.workspace = true`
# Modules (managed by `laravel module:make` and `module:delete`)
```

**2. `src/modules.rs`** (and `pub mod modules;` in `src/lib.rs`):

```rust
// `module:make` and `module:delete` keep this list in step with `Modules/`.
laravel_rust_modules::modules! {
}
```

**3. `src/app.rs`**: load the enabled modules, their seeders, and their migrations:

```rust
use crate::modules;

Application::configure()
    .with_providers(modules::providers)
    .with_seeders(|seeders, _| {
        modules::seeders(seeders);
    })
    .with_migrations(modules::migrations(migrations()))
```

Call `crate::modules::seed().await?;` from your default seeder to seed every module with `db:seed`.

**4. `resources/js/app.tsx`**: resolve `"Blog::Home"` to `Modules/Blog/resources/js/pages/Home.tsx`:

```tsx
import type { ComponentType } from 'react';

const pages = import.meta.glob<{ default: ComponentType }>([
    './pages/**/*.tsx',
    '../../Modules/*/resources/js/pages/**/*.tsx',
]);

function pagePath(name: string): string {
    const [module, page] = name.split('::');
    return page === undefined ? `./pages/${name}.tsx` : `../../Modules/${module}/resources/js/pages/${page}.tsx`;
}

void createInertiaApp({
    resolve: async (name) => {
        const page = pages[pagePath(name)];
        if (!page) throw new Error(`Page not found: ${name}`);
        return (await page()).default;
    },
    // ...
});
```

**5. `resources/views/app.html`**: preload the right page file, and add `Modules/*/resources/js/**/*.tsx` to `include` in `tsconfig.json`:

```html
{% if "::" in page.component %}
    {% set parts = page.component|split("::") %}
    {{ vite("resources/js/app.tsx", "Modules/" ~ parts[0] ~ "/resources/js/pages/" ~ parts[1] ~ ".tsx") }}
{% else %}
    {{ vite("resources/js/app.tsx", "resources/js/pages/" ~ page.component ~ ".tsx") }}
{% endif %}
```

Run `laravel module:setup` to create `Modules/` and `modules_statuses.json`, then `laravel module:make Blog`.

## Usage

### Commands

Every generator takes the name, then the module, which you may leave out after `module:use <Module>`. Add `--force` to overwrite a file.

| nwidart | Here |
| --- | --- |
| `module:make Blog Shop` (`--plain`, `--api`, `--web`, `--disabled`, `--force`) | Same |
| `module:list` (`--only=enabled\|disabled\|ordered`, `--direction`) | Same |
| `module:enable` / `module:disable` (one, several, or all) | Same, warning about `requires` |
| `module:delete`, `module:use`, `module:unuse` | Same |
| `module:dump` | Rebuilds the registry and `Cargo.toml` entries from `Modules/` |
| `module:update`, `module:composer-update` | `module:update`: `cargo update` of the module's own dependencies |
| `module:clear-compiled` | `cargo clean -p <module>` |
| `module:show-model` | Same: fields and relationships |
| `module:setup` | Same |
| `module:migrate`, `module:migrate-status` | Same, for one, several, or all modules |
| `module:migrate-rollback` (`--subpath`), `-reset`, `-refresh`, `-fresh` | Same; see below |
| `module:seed` (`--class`) | Same |
| `module:publish` | Copies `public/` to `public/vendor/<module>/` |
| `module:publish-migration` | Moves the migrations into `database/migrations` |
| `module:publish-config` | Adds the module's `.env.example` settings to the app's |
| `vendor:publish --tag=stubs` | `module:publish-stubs`: copies stubs to `stubs/modules/` |
| `module:make-controller` (`--plain`, `--api`) | `module:make-handler` or `module:make-controller`, also `--model` |
| `module:make-model` (`-m -c -f -s -r -p -R -a --fillable`) | Same; `--fillable=title,body:text,votes:integer` |
| `module:make-migration`, `-seed`, `-factory`, `-policy`, `-request`, `-rule` (`--implicit`), `-resource` (`--collection`), `-middleware`, `-event`, `-listener` (`--event`, `--queued`), `-job` (`--sync`), `-mail`, `-notification`, `-command`, `-provider`, `-event-provider`, `-test` (`--unit`), `-view`, `-component`, `-component-view`, `-enum`, `-exception`, `-channel`, `-observer`, `-scope`, `-service`, `-action`, `-class`, `-helper`, `-interface`, `-trait`, `-repository`, `-cast` | Same names; each writes Rust (or TSX/HTML) and wires the `mod` declarations |
| `module:route-provider` | Adds routes to a `--plain` module |
| Inertia page/component, config, job middleware generators | `module:make-inertia-page`, `-inertia-component`, `-config`, `-job-middleware` |

### API

| nwidart | Here |
| --- | --- |
| `Module::all()`, `getOrdered()`, `allEnabled()`, `allDisabled()`, `getByStatus()` | `Inject<Modules>`: `all()`, `ordered()`, `enabled()`, `disabled()`, `by_status()` |
| `find()`, `findOrFail()`, `has()`, `isEnabled()`, `isDisabled()`, `count()`, `getRequirements()` | `find()`, `find_or_fail()`, `has()`, `is_enabled()`, `is_disabled()`, `count()`, `requirements()` |
| `enable()`, `disable()` | `enable().await`, `disable().await`, dispatching events |
| `getPath()`, `getModulePath()`, `asset('blog:x.png')`, `module_path()` | `path()`, `module_path()`, `asset()`, `laravel_rust_modules::module_path()`, `module_asset()` |
| `$module->getName()`, `getLowerName()`, `getStudlyName()`, `getSnakeName()`, `getDescription()`, `getPriority()`, `get()`, `getComposerAttr()`, `getExtraPath()`, `getRequires()` | `name()`, `lower_name()`, `studly_name()`, `snake_name()`, `description()`, `priority()`, `get()`, `cargo_attr()`, `extra_path()`, `requires()` |
| `ModuleEvent::*` | `events::{ModuleRegistered, ModuleBooted, ModuleCreating, ModuleCreated, ModuleEnabling, ModuleEnabled, ModuleDisabling, ModuleDisabled, ModuleDeleting, ModuleDeleted, ModuleUsed, ModuleUnused}` |
| `config/modules.php` | `ModulesConfig`, set with `MODULES_PATH`, `MODULES_STATUSES_FILE`, `MODULES_STUBS_PATH`, `MODULES_ASSETS_PATH`, `MODULES_REGISTRY_FILE`, `MODULES_USED_FILE`, `MODULES_USER_MODEL`, `MODULE_AUTHOR_NAME`, `MODULE_AUTHOR_EMAIL` |
| `modules_statuses.json` (file activator) | Same file and format |

## Differences from PHP

- **New modules need a rebuild.** Modules compile into the binary; `laravel dev` rebuilds for you. Enabling or disabling only needs a restart.
- **Dependencies between modules go one way.** Cargo forbids cycles: if Enrollment depends on Students, Students can't name Enrollment's types. The app's `User` lives in the app crate, which modules can't import; generated policies and notifications use `MODULES_USER_MODEL` (default `crate::models::User`), so put shared models such as `User` in a module that others depend on.
- **Migrations are forward-only.** Rollback, reset, refresh, and fresh undo a module's migrations by dropping the tables they created. They refuse migrations that alter tables or run SQL, since there's no `down` to run; `--force` forgets those without undoing them.
- **Not ported:** `module:lang` and `module:publish-translation` (the framework has no translations), Laravel Mix, Vapor, and the actuator health indicator. Module pages build with the app's Vite config, so there's no per-module `vite.config.js`.

## Developing

The crate leaves the database driver to the application. To build it alone, pick one: `cargo build --features sqlite`. `cargo test` and `cargo clippy --all-targets` use SQLite automatically.

## License

MIT. Inspired by [nwidart/laravel-modules](https://github.com/nWidart/laravel-modules) (MIT); no code is shared.
