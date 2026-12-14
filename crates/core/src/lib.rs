pub mod audit;
mod audit_store;
mod budget;
mod database;
mod detection;
#[cfg(test)]
mod fuzz;
pub mod performance;
mod projects;
mod quality;
pub mod sca;
mod secrets;
pub mod security;
mod settings;
mod snapshots;
#[cfg(test)]
mod tests;
pub use database::{AppError, Store};
pub use detection::{Detection, Detector};
pub use projects::Project;
use serde::Serialize;
pub use settings::{Language, Preferences, Storage, Theme};
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppStatus {
    pub version: &'static str,
    pub platform: &'static str,
    pub architecture: &'static str,
    pub database_ready: bool,
    pub phase: u8,
}
pub fn status() -> AppStatus {
    AppStatus {
        version: env!("CARGO_PKG_VERSION"),
        platform: std::env::consts::OS,
        architecture: std::env::consts::ARCH,
        database_ready: true,
        phase: 15,
    }
}
