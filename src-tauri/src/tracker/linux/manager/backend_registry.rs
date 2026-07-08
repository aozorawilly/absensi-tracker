use std::sync::Arc;
use serde::Serialize;
use super::capability::SystemCapabilitiesSnapshot;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum BackendState {
    Inactive,
    Initializing,
    Active,
    Failed(String),
}

#[derive(Debug, Clone, Serialize)]
pub struct BackendDescriptor {
    pub name: &'static str,
    pub priority: u32,
    pub api_version: u32,
    pub supported_platforms: &'static [&'static str],
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct BackendMetrics {
    pub success_count: u64,
    pub failure_count: u64,
    pub average_latency_ms: u32,
    pub last_success: Option<chrono::DateTime<chrono::Local>>,
    pub last_error: Option<String>,
}

pub struct BackendContext {
    pub capabilities: SystemCapabilitiesSnapshot,
    pub config: Arc<crate::persistence::LocalState>,
}

#[derive(Debug, Clone, Serialize)]
pub enum BackendError {
    PermissionDenied,
    ServiceUnavailable,
    Unsupported,
    Timeout,
    ConfigurationError,
    Unknown(String),
}

impl std::fmt::Display for BackendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BackendError::PermissionDenied => write!(f, "Permission Denied"),
            BackendError::ServiceUnavailable => write!(f, "Service Unavailable"),
            BackendError::Unsupported => write!(f, "Unsupported"),
            BackendError::Timeout => write!(f, "Timeout"),
            BackendError::ConfigurationError => write!(f, "Configuration Error"),
            BackendError::Unknown(s) => write!(f, "Unknown Error: {}", s),
        }
    }
}

impl std::error::Error for BackendError {}

// Trait generic untuk semua modular backend
pub trait PlatformBackend<T>: Send + Sync {
    fn descriptor(&self) -> &BackendDescriptor;
    fn is_supported(&self, caps: &SystemCapabilitiesSnapshot) -> bool;
    fn quality_score(&self, caps: &SystemCapabilitiesSnapshot, metrics: &BackendMetrics) -> u8;
    fn execute(&self, ctx: &BackendContext) -> Result<T, BackendError>;
}
