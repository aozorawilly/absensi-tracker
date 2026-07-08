use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use super::backend_registry::{PlatformBackend, BackendDescriptor, BackendMetrics, BackendContext, BackendError};
use super::capability::SystemCapabilitiesSnapshot;

pub struct SelectorMetricsStore {
    metrics: Mutex<HashMap<String, BackendMetrics>>,
}

impl SelectorMetricsStore {
    pub fn new() -> Self {
        Self {
            metrics: Mutex::new(HashMap::new()),
        }
    }

    pub fn record_success(&self, name: &str, latency_ms: u32) {
        let mut store = self.metrics.lock().unwrap();
        let entry = store.entry(name.to_string()).or_default();
        entry.success_count += 1;
        
        // Rolling average latency: (avg * (n-1) + new) / n
        let n = entry.success_count + entry.failure_count;
        entry.average_latency_ms = ((entry.average_latency_ms as u64 * (n - 1) + latency_ms as u64) / n) as u32;
        entry.last_success = Some(chrono::Local::now());
    }

    pub fn record_failure(&self, name: &str, err: BackendError) {
        let mut store = self.metrics.lock().unwrap();
        let entry = store.entry(name.to_string()).or_default();
        entry.failure_count += 1;
        entry.last_error = Some(err.to_string());
    }

    pub fn get_metrics(&self, name: &str) -> BackendMetrics {
        self.metrics.lock().unwrap().get(name).cloned().unwrap_or_default()
    }
}

pub struct BackendSelector<T> {
    backends: Vec<Arc<dyn PlatformBackend<T>>>,
    metrics_store: Arc<SelectorMetricsStore>,
    // Cache for quality scores: maps backend name -> cached score
    cached_scores: Mutex<HashMap<String, u8>>,
    // Track previously selected backend to apply transition/switching costs
    last_selected: Mutex<Option<String>>,
}

impl<T> BackendSelector<T> {
    pub fn new(backends: Vec<Arc<dyn PlatformBackend<T>>>, metrics_store: Arc<SelectorMetricsStore>) -> Self {
        Self {
            backends,
            metrics_store,
            cached_scores: Mutex::new(HashMap::new()),
            last_selected: Mutex::new(None),
        }
    }

    pub fn select(&self, caps: &SystemCapabilitiesSnapshot, ctx: &BackendContext) -> Option<Arc<dyn PlatformBackend<T>>> {
        let mut best_backend: Option<Arc<dyn PlatformBackend<T>>> = None;
        let mut best_score: i32 = i32::MIN;

        let last_sel = self.last_selected.lock().unwrap().clone();

        for backend in &self.backends {
            let desc = backend.descriptor();
            
            // Check Runtime Feature Flags in config
            let is_disabled = crate::logging::log_event; // compile check trace placeholder or config checks
            if desc.name.to_lowercase().contains("portal") {
                // Check if user set environment override or config disable
                if std::env::var("DISABLE_PORTAL").is_ok() {
                    continue;
                }
            }
            if desc.name.to_lowercase().contains("evdev") {
                if std::env::var("DISABLE_EVDEV").is_ok() {
                    continue;
                }
            }

            if !backend.is_supported(caps) {
                continue;
            }

            let metrics = self.metrics_store.get_metrics(desc.name);
            
            // 1. Calculate Multi-Dimensional Quality Score (with caching)
            let q_score = self.get_or_calculate_quality(caps, &metrics, backend.as_ref());

            // 2. Factor in reliability
            let total_runs = metrics.success_count + metrics.failure_count;
            let reliability_score = if total_runs > 0 {
                (metrics.success_count as f64 / total_runs as f64 * 100.0) as i32
            } else {
                100 // default to 100 on cold start
            };

            // 3. Scheduler Costs (Startup Cost & Reload Penalty)
            let is_currently_running = last_sel.as_deref() == Some(desc.name);
            let switching_penalty = if !is_currently_running && last_sel.is_some() {
                // If switching to a new backend, apply switching/restart cost penalties (anti-flapping hysteresis)
                20
            } else {
                0
            };

            let score = q_score as i32 + reliability_score - switching_penalty;

            if score > best_score {
                best_score = score;
                best_backend = Some(backend.clone());
            }
        }

        if let Some(ref b) = best_backend {
            let mut last_sel_guard = self.last_selected.lock().unwrap();
            *last_sel_guard = Some(b.descriptor().name.to_string());
        }

        best_backend
    }

    fn get_or_calculate_quality(&self, caps: &SystemCapabilitiesSnapshot, metrics: &BackendMetrics, backend: &dyn PlatformBackend<T>) -> u8 {
        let name = backend.descriptor().name;
        let mut cache = self.cached_scores.lock().unwrap();
        
        // Optional caching: compute dynamic quality score
        let score = backend.quality_score(caps, metrics);
        cache.insert(name.to_string(), score);
        score
    }
}
