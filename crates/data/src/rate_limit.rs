//! App-wide token bucket shared by every data request.
//!
//! * capacity/refill: `per_minute` tokens per minute, burst up to `burst`
//! * priority: waiting `High` requests are served before `Normal`, which go before `Low`
//! * cancellation-safe: dropping a waiting future unregisters it immediately

use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::Notify;
use tokio::time::Instant;
use vni_copilot_core::Priority;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RateLimitConfig {
    pub per_minute: u32,
    pub burst: u32,
}

impl Default for RateLimitConfig {
    fn default() -> Self {
        // vnstock v5 community tier was 60 req/min; keep that app-wide ceiling.
        Self {
            per_minute: 60,
            burst: 60,
        }
    }
}

struct State {
    tokens: f64,
    last: Instant,
    waiting: [u32; 3],
}

struct Inner {
    state: Mutex<State>,
    notify: Notify,
    cfg: RateLimitConfig,
}

impl Inner {
    fn refill(&self, st: &mut State, now: Instant) {
        let elapsed = now.saturating_duration_since(st.last).as_secs_f64();
        let rate = self.cfg.per_minute as f64 / 60.0;
        st.tokens = (st.tokens + elapsed * rate).min(self.cfg.burst as f64);
        st.last = now;
    }

    fn time_until_token(&self, st: &State) -> Duration {
        let rate = self.cfg.per_minute as f64 / 60.0;
        if rate <= 0.0 || st.tokens >= 1.0 {
            return Duration::ZERO;
        }
        Duration::from_secs_f64((1.0 - st.tokens) / rate)
    }
}

struct Waiter {
    inner: Arc<Inner>,
    prio: usize,
}

impl Drop for Waiter {
    fn drop(&mut self) {
        let mut st = self.inner.state.lock().unwrap();
        st.waiting[self.prio] = st.waiting[self.prio].saturating_sub(1);
        drop(st);
        self.inner.notify.notify_waiters();
    }
}

#[derive(Clone)]
pub struct RateLimiter {
    inner: Arc<Inner>,
}

impl RateLimiter {
    pub fn new(cfg: RateLimitConfig) -> Self {
        let burst = cfg.burst.max(1);
        Self {
            inner: Arc::new(Inner {
                state: Mutex::new(State {
                    tokens: burst as f64,
                    last: Instant::now(),
                    waiting: [0; 3],
                }),
                notify: Notify::new(),
                cfg: RateLimitConfig { burst, ..cfg },
            }),
        }
    }

    pub fn config(&self) -> RateLimitConfig {
        self.inner.cfg
    }

    /// Tokens currently available (refilled up to now).
    pub fn available(&self) -> f64 {
        let mut st = self.inner.state.lock().unwrap();
        let now = Instant::now();
        self.inner.refill(&mut st, now);
        st.tokens
    }

    pub async fn acquire(&self, priority: Priority) {
        let p = priority as usize;
        let mut guard: Option<Waiter> = None;
        loop {
            let notified = self.inner.notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();

            let delay = {
                let mut st = self.inner.state.lock().unwrap();
                self.inner.refill(&mut st, Instant::now());
                let higher_waiting = (0..p).any(|i| st.waiting[i] > 0);
                if st.tokens >= 1.0 && !higher_waiting {
                    st.tokens -= 1.0;
                    drop(st);
                    drop(guard.take());
                    return;
                }
                if guard.is_none() {
                    st.waiting[p] += 1;
                    guard = Some(Waiter {
                        inner: self.inner.clone(),
                        prio: p,
                    });
                }
                self.inner.time_until_token(&st)
            };

            tokio::select! {
                _ = &mut notified => {}
                _ = tokio::time::sleep(delay) => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn burst_then_refill_at_rate() {
        let rl = RateLimiter::new(RateLimitConfig {
            per_minute: 120,
            burst: 2,
        });
        let t0 = Instant::now();
        rl.acquire(Priority::Normal).await;
        rl.acquire(Priority::Normal).await;
        assert_eq!(t0.elapsed(), Duration::ZERO);
        rl.acquire(Priority::Normal).await;
        assert_eq!(t0.elapsed(), Duration::from_millis(500));
        rl.acquire(Priority::Normal).await;
        assert_eq!(t0.elapsed(), Duration::from_millis(1000));
    }

    #[tokio::test(start_paused = true)]
    async fn high_priority_jumps_ahead_of_normal_and_low() {
        let rl = RateLimiter::new(RateLimitConfig {
            per_minute: 120,
            burst: 1,
        });
        rl.acquire(Priority::Normal).await; // exhaust burst
        let t0 = Instant::now();

        let low = {
            let rl = rl.clone();
            tokio::spawn(async move {
                rl.acquire(Priority::Low).await;
                (Instant::now() - t0, "low")
            })
        };
        tokio::task::yield_now().await;
        let normal = {
            let rl = rl.clone();
            tokio::spawn(async move {
                rl.acquire(Priority::Normal).await;
                (Instant::now() - t0, "normal")
            })
        };
        tokio::task::yield_now().await;
        let high = {
            let rl = rl.clone();
            tokio::spawn(async move {
                rl.acquire(Priority::High).await;
                (Instant::now() - t0, "high")
            })
        };
        tokio::task::yield_now().await;

        let (h, _, _) = tokio::join!(high, normal, low);
        let (ht, hn) = h.unwrap();
        assert_eq!(hn, "high");
        assert_eq!(ht, Duration::from_millis(500));
    }

    #[tokio::test(start_paused = true)]
    async fn cancelled_high_waiter_does_not_block_normal() {
        let rl = RateLimiter::new(RateLimitConfig {
            per_minute: 120,
            burst: 1,
        });
        rl.acquire(Priority::Normal).await;
        let t0 = Instant::now();
        let high = {
            let rl = rl.clone();
            tokio::spawn(async move { rl.acquire(Priority::High).await })
        };
        tokio::task::yield_now().await;
        let normal = {
            let rl = rl.clone();
            tokio::spawn(async move {
                rl.acquire(Priority::Normal).await;
                Instant::now() - t0
            })
        };
        tokio::task::yield_now().await;
        high.abort();
        let _ = high.await;
        let waited = normal.await.unwrap();
        // The cancelled High waiter must be unregistered so Normal gets the next token (500ms),
        // not the one after that (1000ms).
        assert_eq!(waited, Duration::from_millis(500));
    }

    #[tokio::test]
    async fn default_is_sixty_per_minute() {
        let cfg = RateLimitConfig::default();
        assert_eq!(cfg.per_minute, 60);
        let rl = RateLimiter::new(cfg);
        assert_eq!(rl.available(), 60.0);
        for _ in 0..60 {
            rl.acquire(Priority::High).await;
        }
        assert!(rl.available() < 1.0);
    }
}
