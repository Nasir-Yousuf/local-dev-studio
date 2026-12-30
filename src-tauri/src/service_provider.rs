use serde::{Deserialize, Serialize};

/// Metadata descriptor for an optional managed service provider (`F-19`).
/// Allows future services (Redis, PostgreSQL, Node.js, Mailpit) to plug into process
/// supervision, health probes, Doctor checks, and tray controls without bundling binaries in v1.0.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManagedServiceDescriptor {
    pub id: String,
    pub display_name: String,
    pub category: String,
    pub default_port: Option<u16>,
    pub loopback_only: bool,
    pub bundled: bool,
    pub available_in_v1: bool,
    pub health_summary: String,
}

pub trait ManagedServiceProvider: Send + Sync {
    fn descriptor(&self) -> ManagedServiceDescriptor;
    fn health_summary(&self) -> String;
}

struct FutureServiceDescriptorProvider {
    id: &'static str,
    display_name: &'static str,
    category: &'static str,
    default_port: Option<u16>,
    note: &'static str,
}

impl ManagedServiceProvider for FutureServiceDescriptorProvider {
    fn descriptor(&self) -> ManagedServiceDescriptor {
        ManagedServiceDescriptor {
            id: self.id.into(),
            display_name: self.display_name.into(),
            category: self.category.into(),
            default_port: self.default_port,
            loopback_only: true,
            bundled: false,
            available_in_v1: false,
            health_summary: self.note.into(),
        }
    }

    fn health_summary(&self) -> String {
        self.note.into()
    }
}

pub struct ServiceProviderRegistry {
    providers: Vec<Box<dyn ManagedServiceProvider>>,
}

impl ServiceProviderRegistry {
    pub fn default_with_optional_descriptors() -> Self {
        let mut reg = Self {
            providers: Vec::new(),
        };
        reg.register(Box::new(FutureServiceDescriptorProvider {
            id: "redis",
            display_name: "Redis",
            category: "cache",
            default_port: Some(6379),
            note: "Optional plugin slot (unbundled, planned post-v1.0).",
        }));
        reg.register(Box::new(FutureServiceDescriptorProvider {
            id: "postgresql",
            display_name: "PostgreSQL",
            category: "database",
            default_port: Some(5432),
            note: "Optional plugin slot (unbundled, planned post-v1.0).",
        }));
        reg.register(Box::new(FutureServiceDescriptorProvider {
            id: "nodejs",
            display_name: "Node.js",
            category: "runtime",
            default_port: None,
            note: "Optional plugin slot (unbundled, planned post-v1.0).",
        }));
        reg.register(Box::new(FutureServiceDescriptorProvider {
            id: "mailpit",
            display_name: "Mailpit",
            category: "mail",
            default_port: Some(1025),
            note: "Optional guided external replacement for built-in loopback mail catcher.",
        }));
        reg
    }

    pub fn register(&mut self, provider: Box<dyn ManagedServiceProvider>) {
        self.providers.push(provider);
    }

    pub fn list_descriptors(&self) -> Vec<ManagedServiceDescriptor> {
        self.providers.iter().map(|p| p.descriptor()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_unbundled_optional_service_provider_slots() {
        let reg = ServiceProviderRegistry::default_with_optional_descriptors();
        let list = reg.list_descriptors();
        assert_eq!(list.len(), 4);
        assert!(list.iter().all(|d| !d.bundled && d.loopback_only));
        assert!(list.iter().any(|d| d.id == "redis"));
        assert!(list.iter().any(|d| d.id == "postgresql"));
        assert!(list.iter().any(|d| d.id == "nodejs"));
        assert!(list.iter().any(|d| d.id == "mailpit"));
    }
}
