//! TTL cache and single-flight request coalescing.
//!
//! Both store type-erased values (`Arc<dyn Any>`) so one cache/coalescer can serve every
//! envelope type without generics leaking into the provider.

use std::any::Any;
use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::Notify;
use tokio::time::Instant;
use vni_copilot_core::CoreError;

pub type AnyValue = Arc<dyn Any + Send + Sync>;

/// TTL cache with stale reads: `get` returns `fresh = false` for expired entries so the
/// caller can serve them flagged `stale` when the upstream request fails.
#[derive(Default)]
pub struct TtlCache {
    inner: Mutex<HashMap<String, (Instant, AnyValue)>>,
}

impl TtlCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get<T: Clone + Send + Sync + 'static>(&self, key: &str) -> Option<(T, bool)> {
        let guard = self.inner.lock().unwrap();
        let (expires_at, value) = guard.get(key)?;
        let fresh = Instant::now() < *expires_at;
        let typed = value.clone().downcast::<T>().ok()?;
        Some(((*typed).clone(), fresh))
    }

    pub fn insert<T: Send + Sync + 'static>(&self, key: String, value: T, ttl: Duration) {
        let mut guard = self.inner.lock().unwrap();
        guard.insert(key, (Instant::now() + ttl, Arc::new(value)));
    }

    pub fn remove(&self, key: &str) {
        self.inner.lock().unwrap().remove(key);
    }

    pub fn clear(&self) {
        self.inner.lock().unwrap().clear();
    }

    pub fn len(&self) -> usize {
        self.inner.lock().unwrap().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

struct Flight {
    result: Mutex<Option<Result<AnyValue, CoreError>>>,
    notify: Notify,
}

impl Flight {
    fn new() -> Self {
        Self {
            result: Mutex::new(None),
            notify: Notify::new(),
        }
    }
}

/// Single-flight: concurrent callers with the same key share one in-flight load.
#[derive(Clone, Default)]
pub struct Coalescer {
    inflight: Arc<Mutex<HashMap<String, Arc<Flight>>>>,
}

impl Coalescer {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn run<F, Fut>(&self, key: String, load: F) -> Result<AnyValue, CoreError>
    where
        F: FnOnce() -> Fut + Send + 'static,
        Fut: Future<Output = Result<AnyValue, CoreError>> + Send + 'static,
    {
        let (flight, is_leader) = {
            let mut map = self.inflight.lock().unwrap();
            match map.get(&key) {
                Some(existing) => (existing.clone(), false),
                None => {
                    let flight = Arc::new(Flight::new());
                    map.insert(key.clone(), flight.clone());
                    (flight, true)
                }
            }
        };

        if is_leader {
            let map = self.inflight.clone();
            let flight = flight.clone();
            let key = key.clone();
            // Spawned so the load survives cancellation of the caller that started it.
            tokio::spawn(async move {
                let result = load().await;
                *flight.result.lock().unwrap() = Some(result);
                map.lock().unwrap().remove(&key);
                flight.notify.notify_waiters();
            });
        }

        loop {
            let notified = flight.notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if let Some(result) = flight.result.lock().unwrap().clone() {
                return result;
            }
            notified.await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[tokio::test(start_paused = true)]
    async fn ttl_cache_marks_expired_entries_not_fresh() {
        let cache = TtlCache::new();
        cache.insert("k".to_string(), 42u32, Duration::from_secs(10));
        let (v, fresh) = cache.get::<u32>("k").unwrap();
        assert_eq!(v, 42);
        assert!(fresh);
        tokio::time::advance(Duration::from_secs(11)).await;
        let (v, fresh) = cache.get::<u32>("k").unwrap();
        assert_eq!(v, 42);
        assert!(!fresh);
        // wrong type is treated as a miss, never a panic
        assert!(cache.get::<String>("k").is_none());
        assert!(cache.get::<u32>("missing").is_none());
    }

    #[tokio::test]
    async fn coalesces_concurrent_loads_into_one() {
        let coalescer = Coalescer::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let mut handles = Vec::new();
        for _ in 0..8 {
            let c = coalescer.clone();
            let calls = calls.clone();
            handles.push(tokio::spawn(async move {
                c.run("key".to_string(), move || async move {
                    calls.fetch_add(1, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(30)).await;
                    Ok(Arc::new(7u32) as AnyValue)
                })
                .await
            }));
        }
        let mut values = Vec::new();
        for h in handles {
            let v = h.await.unwrap().unwrap();
            values.push(*v.downcast::<u32>().unwrap());
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(values, vec![7; 8]);
        // entry is removed after completion, so the next call starts a new load
        let v = coalescer
            .run("key".to_string(), || async {
                Ok(Arc::new(8u32) as AnyValue)
            })
            .await
            .unwrap();
        assert_eq!(*v.downcast::<u32>().unwrap(), 8);
    }

    #[tokio::test]
    async fn errors_are_shared_with_followers_and_not_cached_in_flight_map() {
        let coalescer = Coalescer::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let c1 = coalescer.clone();
        let n1 = calls.clone();
        let h1 = tokio::spawn(async move {
            c1.run("k".to_string(), move || async move {
                n1.fetch_add(1, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(20)).await;
                Err(CoreError::sidecar("UPSTREAM_ERROR", "boom", true))
            })
            .await
        });
        tokio::task::yield_now().await;
        let c2 = coalescer.clone();
        let n2 = calls.clone();
        let h2 = tokio::spawn(async move {
            c2.run("k".to_string(), move || async move {
                n2.fetch_add(1, Ordering::SeqCst);
                Ok(Arc::new(1u32) as AnyValue)
            })
            .await
        });
        let r1 = h1.await.unwrap();
        let r2 = h2.await.unwrap();
        assert!(r1.is_err());
        assert!(r2.is_err());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn leader_cancellation_does_not_strand_followers() {
        let coalescer = Coalescer::new();
        let c1 = coalescer.clone();
        let leader = tokio::spawn(async move {
            c1.run("k".to_string(), || async {
                tokio::time::sleep(Duration::from_millis(40)).await;
                Ok(Arc::new("done") as AnyValue)
            })
            .await
        });
        tokio::task::yield_now().await;
        let c2 = coalescer.clone();
        let follower = tokio::spawn(async move {
            c2.run("k".to_string(), || async {
                unreachable!("follower must not run the loader")
            })
            .await
        });
        leader.abort();
        let _ = leader.await;
        let value = follower.await.unwrap().unwrap();
        assert_eq!(*value.downcast::<&'static str>().unwrap(), "done");
    }
}
