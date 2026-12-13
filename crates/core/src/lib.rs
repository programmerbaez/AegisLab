mod settings;
pub use settings::{AppError, Preferences, Store};
use serde::Serialize;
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
    AppStatus { version: env!("CARGO_PKG_VERSION"), platform: std::env::consts::OS,
        architecture: std::env::consts::ARCH, database_ready: true, phase: 2 }
}
