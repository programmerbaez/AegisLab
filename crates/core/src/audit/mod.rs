//! Planes aprobados y motores locales. No depende de Tauri.
mod api;
mod auth;
mod database;
pub use api::{import_api_contract, ApiCase, ApiConfig, Endpoint, Field};
pub mod regression;
mod scheduler;
mod web;
pub use crate::quality::{Finding, Review};
pub use auth::{AuthConfig, Decision};
pub use database::{DatabasePlan, DbCheck};
pub use scheduler::{ManualRead, Orchestrator};
pub use web::{CheckStatus, WebCheck};
#[cfg(test)]
mod tests;

use crate::{
    detection::{Scope, SourceCache},
    Detector, Store,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicBool, AtomicU8, Ordering},
        Arc,
    },
};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Profile {
    Quick,
    Full,
    Deep,
    Performance,
    Custom,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum State {
    Queued,
    Running,
    Cancelling,
    Cancelled,
    Completed,
    Partial,
    Failed,
    TimedOut,
    Skipped,
    Interrupted,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Engine {
    pub id: String,
    pub version: String,
    pub technologies: Vec<String>,
    pub capabilities: Vec<String>,
    pub requirements: Vec<String>,
    pub risk: String,
    pub cpu_percent: u8,
    pub memory_mb: u32,
    pub timeout_ms: u64,
    pub parameters: Vec<String>,
    pub skip: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<DatabasePlan>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api: Option<ApiConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth: Option<AuthConfig>,
    pub id: String,
    pub project_id: i64,
    pub project: String,
    pub path: String,
    pub profile: Profile,
    pub exclusions: Vec<String>,
    pub engines: Vec<Engine>,
    pub concurrency: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub id: String,
    pub plan: Plan,
    pub state: State,
    pub progress: u8,
    pub elapsed_ms: u64,
    pub results: Vec<Outcome>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub database_checks: Vec<DbCheck>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cases: Vec<ApiCase>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub matrix: Vec<Decision>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<WebCheck>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub findings: Vec<Finding>,
    pub engine: String,
    pub state: State,
    pub passed: u32,
    pub metrics: BTreeMap<String, u64>,
    pub error: Option<String>,
    pub elapsed_ms: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub id: String,
    pub state: State,
    pub progress: u8,
    pub engine: Option<String>,
    pub elapsed_ms: u64,
}

pub struct Context<'a> {
    pub plan: &'a Plan,
    scope: &'a Scope,
    cancel: &'a AtomicBool,
    progress: &'a AtomicU8,
}

impl Context<'_> {
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    pub fn progress(&self, percent: u8) {
        self.progress.fetch_max(percent.min(99), Ordering::Relaxed);
    }
}

#[derive(Default)]
pub struct Report {
    pub database_checks: Vec<DbCheck>,
    pub cases: Vec<ApiCase>,
    pub matrix: Vec<Decision>,
    pub checks: Vec<WebCheck>,
    pub findings: Vec<Finding>,
    pub passed: u32,
    pub metrics: BTreeMap<String, u64>,
    pub partial: bool,
}

pub trait Scanner: Send + Sync {
    fn descriptor(&self) -> Engine;
    fn run(&self, context: Context<'_>) -> Result<Report, &'static str>;
}

struct Inventory;
struct Desktop;

struct Secrets {
    history: bool,
}

impl Scanner for Secrets {
    fn descriptor(&self) -> Engine {
        let id = if self.history {
            "gitHistory"
        } else {
            "secrets"
        };
        Engine {
            id: id.into(),
            capabilities: vec![id.into()],
            ..Inventory.descriptor()
        }
    }

    fn run(&self, ctx: Context<'_>) -> Result<Report, &'static str> {
        crate::detection::scan_secrets(ctx.scope, &ctx.plan.exclusions, ctx.cancel, self.history)
            .map_err(|_| "secrets")
    }
}

impl Scanner for SourceCache {
    fn descriptor(&self) -> Engine {
        Engine {
            id: "quality".into(),
            capabilities: vec!["quality".into()],
            ..Inventory.descriptor()
        }
    }

    fn run(&self, ctx: Context<'_>) -> Result<Report, &'static str> {
        let result = self
            .analyze(ctx.scope, &ctx.plan.exclusions, ctx.cancel)
            .map_err(|_| "quality")?;
        Ok(Report {
            metrics: BTreeMap::from([
                ("files".into(), result.files as u64),
                ("reused".into(), result.reused as u64),
                ("findings".into(), result.findings.len() as u64),
                ("limited".into(), result.limited as u64),
            ]),
            partial: result.limited || result.files == 0,
            findings: result.findings,
            ..Report::default()
        })
    }
}

impl Scanner for Inventory {
    fn descriptor(&self) -> Engine {
        Engine {
            id: "inventory".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            technologies: vec!["*".into()],
            capabilities: vec!["inventory".into()],
            requirements: vec!["local".into()],
            risk: "readOnly".into(),
            cpu_percent: 10,
            memory_mb: 256,
            timeout_ms: 120_000,
            parameters: vec!["exclusions".into()],
            skip: None,
        }
    }

    fn run(&self, ctx: Context<'_>) -> Result<Report, &'static str> {
        let detection = Detector::default()
            .detect_with_progress(ctx.scope, &ctx.plan.exclusions, ctx.cancel, || {
                ctx.progress(50)
            })
            .map_err(|_| "inventory")?;
        let metrics = detection.inventory_metrics();
        Ok(Report {
            partial: metrics["limited"] != 0 || metrics["files"] == 0,
            metrics,
            ..Report::default()
        })
    }
}

impl Scanner for Desktop {
    fn descriptor(&self) -> Engine {
        Engine {
            id: "desktop".into(),
            technologies: vec![
                "Rust".into(),
                "Tauri".into(),
                "Swift".into(),
                "C".into(),
                "C++".into(),
            ],
            capabilities: vec!["desktop-static".into()],
            ..Inventory.descriptor()
        }
    }
    fn run(&self, ctx: Context<'_>) -> Result<Report, &'static str> {
        let (findings, files, limited) =
            crate::detection::desktop::scan(ctx.scope, &ctx.plan.exclusions, ctx.cancel)
                .map_err(|_| "desktop")?;
        Ok(Report {
            partial: limited,
            metrics: BTreeMap::from([
                ("files".into(), files as u64),
                ("findings".into(), findings.len() as u64),
                ("limited".into(), u64::from(limited)),
            ]),
            findings,
            ..Report::default()
        })
    }
}
