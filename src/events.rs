//! Module lifecycle events, the counterparts of nwidart's `ModuleEvent` constants.
//!
//! Listen for them like any other event:
//!
//! ```ignore
//! #[listener]
//! async fn log_enabled(event: Event<ModuleEnabled>) {
//!     tracing::info!("{} enabled", event.module);
//! }
//! ```

use laravel::event::Event;

macro_rules! events {
    ($($(#[$doc:meta])* $event:ident),* $(,)?) => {
        $(
            $(#[$doc])*
            #[derive(Debug, Clone, Event)]
            pub struct $event {
                /// The module's name.
                pub module: String,
            }
        )*
    };
}

events! {
    /// After the module's service provider registered, when the application boots.
    ModuleRegistered,
    /// When the application boots, once per enabled module, in priority order.
    ModuleBooted,
    /// Before `module:make` creates the module.
    ModuleCreating,
    /// After `module:make` created the module.
    ModuleCreated,
    ModuleEnabling,
    ModuleEnabled,
    ModuleDisabling,
    ModuleDisabled,
    ModuleDeleting,
    ModuleDeleted,
    /// After `module:use` chose the module for later commands.
    ModuleUsed,
    /// After `module:unuse` forgot the module in use.
    ModuleUnused,
}
