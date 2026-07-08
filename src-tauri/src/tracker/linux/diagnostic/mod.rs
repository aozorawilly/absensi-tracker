use serde::Serialize;
use super::manager::backend_registry::{BackendDescriptor, BackendMetrics, BackendState};

#[derive(Debug, Clone, Serialize)]
pub struct BackendDiagnosticResult {
    pub name: String,
    pub is_supported: bool,
    pub active_state: BackendState,
    pub quality_score: u8,
    pub metrics: BackendMetrics,
    pub selection_reason: &'static str,
}

pub struct DiagnosticStore {
    results: std::sync::Mutex<Vec<BackendDiagnosticResult>>,
}

impl DiagnosticStore {
    pub fn new() -> Self {
        Self {
            results: std::sync::Mutex::new(Vec::new()),
        }
    }

    pub fn update_diagnostic(&self, res: BackendDiagnosticResult) {
        let mut g = self.results.lock().unwrap();
        if let Some(idx) = g.iter().position(|r| r.name == res.name) {
            g[idx] = res;
        } else {
            g.push(res);
        }
    }

    pub fn get_report(&self) -> String {
        let g = self.results.lock().unwrap();
        let mut r = String::new();
        r.push_str("===================== DETAILED BACKEND DIAGNOSTIC ====================\n");
        for item in g.iter() {
            r.push_str(&format!(
                "- {:<18}: is_supported={:<5} state={:?} score={} (reason: {})\n",
                item.name,
                item.is_supported,
                item.active_state,
                item.quality_score,
                item.selection_reason
            ));
        }
        r.push_str("======================================================================\n");
        r
    }
}
