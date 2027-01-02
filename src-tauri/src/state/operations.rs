use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::RwLock;

use repolens_core::CancellationFlag;
use uuid::Uuid;

/// Metadata and cooperative cancellation handle for an active repository operation.
#[derive(Debug, Clone)]
pub struct ActiveOperationEntry {
    pub session_id: Option<Uuid>,
    pub kind: String,
    pub cancel: CancellationFlag,
    instances: Vec<u64>,
}

/// Thread-safe registry tracking active repository operations for cooperative cancellation.
#[derive(Default)]
pub struct OperationRegistry {
    entries: RwLock<HashMap<(Option<Uuid>, String), ActiveOperationEntry>>,
    next_instance_id: AtomicU64,
}

impl OperationRegistry {
    /// Creates an empty operation registry.
    pub fn new() -> Self {
        Self {
            entries: RwLock::new(HashMap::new()),
            next_instance_id: AtomicU64::new(1),
        }
    }

    fn register_instance(
        &self,
        operation_id: String,
        session_id: Option<Uuid>,
        kind: impl Into<String>,
    ) -> (CancellationFlag, u64) {
        let instance_id = self.next_instance_id.fetch_add(1, Ordering::Relaxed);
        let kind = kind.into();
        let key = (session_id, operation_id);
        let mut guard = self
            .entries
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        if let Some(existing) = guard.get_mut(&key) {
            existing.instances.push(instance_id);
            return (existing.cancel.clone(), instance_id);
        }

        let cancel = CancellationFlag::new();
        guard.insert(
            key,
            ActiveOperationEntry {
                session_id,
                kind,
                cancel: cancel.clone(),
                instances: vec![instance_id],
            },
        );
        (cancel, instance_id)
    }

    fn release_instance(&self, session_id: Option<Uuid>, operation_id: &str, instance_id: u64) {
        let key = (session_id, operation_id.to_string());
        let mut guard = self
            .entries
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        let should_remove = match guard.get_mut(&key) {
            Some(entry) => {
                entry.instances.retain(|&id| id != instance_id);
                entry.instances.is_empty()
            }
            None => false,
        };

        if should_remove {
            guard.remove(&key);
        }
    }

    /// Registers an active operation and returns its cooperative cancellation flag.
    pub fn register(
        &self,
        operation_id: String,
        session_id: Option<Uuid>,
        kind: impl Into<String>,
    ) -> CancellationFlag {
        self.register_instance(operation_id, session_id, kind).0
    }

    /// Signals cooperative cancellation for an active operation ID scoped to `session_id`
    /// when `Some`, or across all entries matching `operation_id` when `None`.
    pub fn cancel_for_session(&self, session_id: Option<Uuid>, operation_id: &str) -> bool {
        let guard = self
            .entries
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        match session_id {
            Some(sid) => {
                let key = (Some(sid), operation_id.to_string());
                if let Some(entry) = guard.get(&key) {
                    entry.cancel.cancel();
                    true
                } else {
                    false
                }
            }
            None => {
                let mut cancelled_any = false;
                for ((_, entry_op_id), entry) in guard.iter() {
                    if entry_op_id == operation_id {
                        entry.cancel.cancel();
                        cancelled_any = true;
                    }
                }
                cancelled_any
            }
        }
    }

    /// Signals cooperative cancellation for an active operation ID.
    pub fn cancel(&self, operation_id: &str) -> bool {
        self.cancel_for_session(None, operation_id)
    }

    /// Signals cooperative cancellation for every active operation belonging to `session_id`.
    pub fn cancel_session(&self, session_id: Uuid) -> usize {
        let guard = self
            .entries
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        let mut cancelled_count = 0usize;
        for entry in guard.values() {
            if entry.session_id == Some(session_id) {
                entry.cancel.cancel();
                cancelled_count += 1;
            }
        }
        cancelled_count
    }

    /// Removes an active operation entry scoped to `session_id` when `Some`, or all entries
    /// matching `operation_id` when `None`.
    pub fn remove_for_session(&self, session_id: Option<Uuid>, operation_id: &str) -> bool {
        let mut guard = self
            .entries
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        match session_id {
            Some(sid) => guard
                .remove(&(Some(sid), operation_id.to_string()))
                .is_some(),
            None => {
                let before = guard.len();
                guard.retain(|(_, entry_op_id), _| entry_op_id != operation_id);
                guard.len() != before
            }
        }
    }

    /// Removes active operation entries by ID.
    pub fn remove(&self, operation_id: &str) {
        self.remove_for_session(None, operation_id);
    }

    /// Returns the number of currently active registered operations.
    pub fn active_count(&self) -> usize {
        let guard = self
            .entries
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.len()
    }
}

/// RAII guard that removes its registered operation from [`OperationRegistry`] when dropped.
pub struct OperationGuard<'a> {
    registry: &'a OperationRegistry,
    session_id: Option<Uuid>,
    operation_id: String,
    instance_id: u64,
    cancel: CancellationFlag,
}

impl<'a> OperationGuard<'a> {
    /// Registers an operation on `registry` and returns an RAII guard holding its cancellation flag.
    pub fn new(
        registry: &'a OperationRegistry,
        operation_id: impl Into<String>,
        session_id: Option<Uuid>,
        kind: impl Into<String>,
    ) -> Self {
        let operation_id = operation_id.into();
        let (cancel, instance_id) =
            registry.register_instance(operation_id.clone(), session_id, kind);
        Self {
            registry,
            session_id,
            operation_id,
            instance_id,
            cancel,
        }
    }

    /// Returns the registered operation identifier.
    pub fn operation_id(&self) -> &str {
        &self.operation_id
    }

    /// Returns a cloned cooperative cancellation flag for this operation.
    pub fn cancellation(&self) -> CancellationFlag {
        self.cancel.clone()
    }
}

impl Drop for OperationGuard<'_> {
    fn drop(&mut self) {
        self.registry
            .release_instance(self.session_id, &self.operation_id, self.instance_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registers_cancels_and_removes_operations_and_sessions() {
        let registry = OperationRegistry::new();
        let session_a = Uuid::new_v4();
        let session_b = Uuid::new_v4();

        let flag_a1 = registry.register("op-a1".into(), Some(session_a), "history");
        let flag_a2 = registry.register("op-a2".into(), Some(session_a), "analytics");
        let flag_b1 = registry.register("op-b1".into(), Some(session_b), "graph");

        assert_eq!(registry.active_count(), 3);
        assert!(!flag_a1.is_cancelled());
        assert!(!flag_a2.is_cancelled());
        assert!(!flag_b1.is_cancelled());

        assert!(registry.cancel("op-a1"));
        assert!(flag_a1.is_cancelled());
        assert!(!flag_a2.is_cancelled());
        assert!(!flag_b1.is_cancelled());
        assert!(!registry.cancel("missing-op"));

        assert_eq!(registry.cancel_session(session_a), 2);
        assert!(flag_a2.is_cancelled());
        assert!(!flag_b1.is_cancelled());

        registry.remove("op-a1");
        registry.remove("op-a2");
        registry.remove("op-b1");
        assert_eq!(registry.active_count(), 0);
    }

    #[test]
    fn operation_guard_cleans_up_on_drop_and_panic_and_supports_shared_batches() {
        let registry = OperationRegistry::new();
        let session = Uuid::new_v4();

        {
            let g1 = OperationGuard::new(&registry, "batch-1", Some(session), "history");
            let g2 = OperationGuard::new(&registry, "batch-1", Some(session), "graph");
            assert_eq!(registry.active_count(), 1);
            assert!(registry.cancel("batch-1"));
            assert!(g1.cancellation().is_cancelled());
            assert!(g2.cancellation().is_cancelled());

            drop(g1);
            // Batch entry stays active until the second guard also drops.
            assert_eq!(registry.active_count(), 1);
        }
        assert_eq!(registry.active_count(), 0);

        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = OperationGuard::new(&registry, "panic-op", Some(session), "analytics");
            assert_eq!(registry.active_count(), 1);
            panic!("simulated panic");
        }));
        assert!(panicked.is_err());
        assert_eq!(registry.active_count(), 0);
    }

    #[test]
    fn isolates_identical_operation_ids_across_sessions() {
        let registry = OperationRegistry::new();
        let session_a = Uuid::new_v4();
        let session_b = Uuid::new_v4();

        // 1. Guards with identical operation_id in distinct sessions stay isolated, while
        //    concurrent instances in the same session still share one entry & flag.
        let guard_a1 = OperationGuard::new(&registry, "shared-op", Some(session_a), "history");
        let guard_a2 = OperationGuard::new(&registry, "shared-op", Some(session_a), "graph");
        let guard_b = OperationGuard::new(&registry, "shared-op", Some(session_b), "history");

        assert_eq!(registry.active_count(), 2);
        assert!(!guard_a1.cancellation().is_cancelled());
        assert!(!guard_a2.cancellation().is_cancelled());
        assert!(!guard_b.cancellation().is_cancelled());

        assert!(registry.cancel_for_session(Some(session_b), "shared-op"));
        assert!(guard_b.cancellation().is_cancelled());
        assert!(!guard_a1.cancellation().is_cancelled());
        assert!(!guard_a2.cancellation().is_cancelled());

        // Dropping Session B's guard never evicts Session A's entry.
        drop(guard_b);
        assert_eq!(registry.active_count(), 1);
        assert!(!registry.cancel_for_session(Some(session_b), "shared-op"));

        assert_eq!(registry.cancel_session(session_a), 1);
        assert!(guard_a1.cancellation().is_cancelled());
        assert!(guard_a2.cancellation().is_cancelled());

        drop(guard_a1);
        assert_eq!(registry.active_count(), 1);
        drop(guard_a2);
        assert_eq!(registry.active_count(), 0);

        // 2. Direct register / remove_for_session / cancel_for_session(None, ...) behavior.
        let flag_a = registry.register("dup-op".into(), Some(session_a), "history");
        let flag_b = registry.register("dup-op".into(), Some(session_b), "history");
        let flag_none = registry.register("dup-op".into(), None, "history");
        assert_eq!(registry.active_count(), 3);

        assert!(registry.remove_for_session(Some(session_b), "dup-op"));
        assert_eq!(registry.active_count(), 2);
        assert!(!registry.remove_for_session(Some(session_b), "dup-op"));
        assert!(!flag_a.is_cancelled());
        assert!(!flag_none.is_cancelled());

        assert!(registry.cancel_for_session(None, "dup-op"));
        assert!(flag_a.is_cancelled());
        assert!(flag_none.is_cancelled());
        assert!(!flag_b.is_cancelled());

        registry.remove("dup-op");
        assert_eq!(registry.active_count(), 0);
    }
}
