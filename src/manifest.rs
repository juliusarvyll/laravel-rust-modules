use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// A module's `module.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Manifest {
    pub name: String,
    #[serde(default)]
    pub alias: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub keywords: Vec<String>,
    /// Lower numbers boot first.
    #[serde(default)]
    pub priority: i64,
    /// Modules that must be enabled for this one to work.
    #[serde(default)]
    pub requires: Vec<String>,
    /// Any other keys, readable with [`Module::get`](crate::Module::get).
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Manifest {
    pub fn parse(json: &str) -> laravel::Result<Self> {
        Ok(serde_json::from_str(json)?)
    }
}
