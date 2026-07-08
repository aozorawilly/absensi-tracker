use std::sync::Arc;
use std::collections::HashMap;
use crate::tracker::linux::manager::capability::{SystemCapabilitiesSnapshot, CapabilityType, CapabilityState, CapabilityStatus};
use crate::tracker::linux::manager::backend_registry::{PlatformBackend, BackendDescriptor, BackendMetrics, BackendContext, BackendError};
use crate::tracker::linux::manager::backend_selector::{BackendSelector, SelectorMetricsStore};

// Mock Backend: Portal Screenshot
pub struct MockPortalScreenshot;
impl PlatformBackend<Vec<u8>> for MockPortalScreenshot {
    fn descriptor(&self) -> &BackendDescriptor {
        &BackendDescriptor {
            name: "PortalScreenshot",
            priority: 100,
            api_version: 1,
            supported_platforms: &["wayland", "x11"],
        }
    }

    fn is_supported(&self, caps: &SystemCapabilitiesSnapshot) -> bool {
        if let Some(status) = caps.capabilities.get(&CapabilityType::PortalScreenshot) {
            status.state == CapabilityState::Supported
        } else {
            false
        }
    }

    fn quality_score(&self, _caps: &SystemCapabilitiesSnapshot, _metrics: &BackendMetrics) -> u8 {
        100
    }

    fn execute(&self, _ctx: &BackendContext) -> Result<Vec<u8>, BackendError> {
        Ok(vec![1, 2, 3, 4])
    }
}

// Mock Backend: Grim Screenshot
pub struct MockGrimScreenshot;
impl PlatformBackend<Vec<u8>> for MockGrimScreenshot {
    fn descriptor(&self) -> &BackendDescriptor {
        &BackendDescriptor {
            name: "GrimScreenshot",
            priority: 90,
            api_version: 1,
            supported_platforms: &["wayland"],
        }
    }

    fn is_supported(&self, caps: &SystemCapabilitiesSnapshot) -> bool {
        if let Some(status) = caps.capabilities.get(&CapabilityType::GrimScreenshot) {
            status.state == CapabilityState::Supported
        } else {
            false
        }
    }

    fn quality_score(&self, _caps: &SystemCapabilitiesSnapshot, _metrics: &BackendMetrics) -> u8 {
        90
    }

    fn execute(&self, _ctx: &BackendContext) -> Result<Vec<u8>, BackendError> {
        Ok(vec![5, 6, 7])
    }
}

#[test]
fn test_selector_prioritizes_portal_over_grim() {
    let mut caps = HashMap::new();
    caps.insert(CapabilityType::PortalScreenshot, CapabilityStatus {
        state: CapabilityState::Supported,
        reason: None,
        confidence: 100,
    });
    caps.insert(CapabilityType::GrimScreenshot, CapabilityStatus {
        state: CapabilityState::Supported,
        reason: None,
        confidence: 100,
    });

    let snapshot = SystemCapabilitiesSnapshot {
        version: 1,
        session: "wayland".to_string(),
        desktop: "gnome".to_string(),
        capabilities: caps,
    };

    let metrics_store = Arc::new(SelectorMetricsStore::new());
    let portal = Arc::new(MockPortalScreenshot) as Arc<dyn PlatformBackend<Vec<u8>>>;
    let grim = Arc::new(MockGrimScreenshot) as Arc<dyn PlatformBackend<Vec<u8>>>;

    let selector = BackendSelector::new(vec![portal.clone(), grim.clone()], metrics_store);
    
    let config = Arc::new(crate::persistence::LocalState::default());
    let ctx = BackendContext {
        capabilities: snapshot,
        config,
    };

    let chosen = selector.select(&ctx.capabilities, &ctx);
    assert!(chosen.is_some());
    assert_eq!(chosen.unwrap().descriptor().name, "PortalScreenshot");
}

#[test]
fn test_selector_falls_back_to_grim_when_portal_unsupported() {
    let mut caps = HashMap::new();
    caps.insert(CapabilityType::PortalScreenshot, CapabilityStatus {
        state: CapabilityState::Unsupported,
        reason: Some("D-Bus inactive".to_string()),
        confidence: 100,
    });
    caps.insert(CapabilityType::GrimScreenshot, CapabilityStatus {
        state: CapabilityState::Supported,
        reason: None,
        confidence: 100,
    });

    let snapshot = SystemCapabilitiesSnapshot {
        version: 1,
        session: "wayland".to_string(),
        desktop: "gnome".to_string(),
        capabilities: caps,
    };

    let metrics_store = Arc::new(SelectorMetricsStore::new());
    let portal = Arc::new(MockPortalScreenshot) as Arc<dyn PlatformBackend<Vec<u8>>>;
    let grim = Arc::new(MockGrimScreenshot) as Arc<dyn PlatformBackend<Vec<u8>>>;

    let selector = BackendSelector::new(vec![portal, grim], metrics_store);
    
    let config = Arc::new(crate::persistence::LocalState::default());
    let ctx = BackendContext {
        capabilities: snapshot,
        config,
    };

    let chosen = selector.select(&ctx.capabilities, &ctx);
    assert!(chosen.is_some());
    assert_eq!(chosen.unwrap().descriptor().name, "GrimScreenshot");
}
