//! Rolling request reservations for configured model limits.

use std::collections::{BTreeMap, VecDeque};
use std::num::NonZeroU64;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const WINDOW: Duration = Duration::from_secs(60);

/// The configured provider and the model ID sent to it. Both must come from trusted resolution,
/// not from a reply. Model aliases that resolve to the same pair share capacity.
#[derive(Clone, Copy)]
pub struct RateKey<'a> {
    pub provider: &'a str,
    pub wire_model: &'a str,
}

/// A reservation table shared by threads in one process. It does not coordinate with other
/// processes or persist reservations across restarts.
#[derive(Default)]
pub struct RequestRate {
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    providers: BTreeMap<String, BTreeMap<String, VecDeque<Instant>>>,
    sweep_at: Option<Instant>,
}

impl RequestRate {
    /// The table shared by clients in this process.
    pub fn process() -> &'static Self {
        static RATE: OnceLock<RequestRate> = OnceLock::new();
        RATE.get_or_init(Self::default)
    }

    /// Reserve one request (`Ok`), or return the earliest deadline to try again (`Err`).
    pub fn reserve(&self, key: RateKey<'_>, rate: NonZeroU64) -> Result<(), Instant> {
        self.reserve_with_clock(key, rate, Instant::now)
    }

    fn reserve_with_clock(
        &self,
        key: RateKey<'_>,
        rate: NonZeroU64,
        now: impl Fn() -> Instant,
    ) -> Result<(), Instant> {
        match self.reserve_if(key, rate, now, |_| Ok::<_, std::convert::Infallible>(())) {
            Ok(None) => Ok(()),
            Ok(Some(deadline)) => Err(deadline),
            Err(never) => match never {},
        }
    }

    /// Return `Ok(None)` for a committed reservation and `Ok(Some(deadline))` to try again.
    /// `check` can decline before either outcome. It runs under the lock after the sweep, just
    /// before the reservation can be recorded; it must not wait or call back into the table.
    pub(crate) fn reserve_if<E>(
        &self,
        key: RateKey<'_>,
        rate: NonZeroU64,
        now: impl Fn() -> Instant,
        check: impl FnOnce(Instant) -> Result<(), E>,
    ) -> Result<Option<Instant>, E> {
        let Ok(mut state) = self.state.lock() else {
            unreachable!("request reservations lock poisoned");
        };
        let sweep_time = now();
        state.sweep(sweep_time);

        let expires = state
            .providers
            .entry(key.provider.to_owned())
            .or_default()
            .entry(key.wire_model.to_owned())
            .or_default();
        discard_expired(expires, sweep_time);

        let limit = usize::try_from(rate.get()).unwrap_or(usize::MAX);
        // If a caller now supplies a lower rate, more than one entry may need to expire.
        let next = (expires.len() >= limit).then(|| expires[expires.len() - limit]);
        // Sample again after locking and housekeeping so neither can hide a crossed cutoff.
        let committed_at = now();
        check(committed_at)?;
        if next.is_none() {
            expires.push_back(committed_at + WINDOW);
        }
        Ok(next)
    }
}

impl State {
    // Sweep inactive keys on demand, at most once per minute. The sweep visits the configured
    // keys in the table; no background thread or history of already expired requests is needed.
    fn sweep(&mut self, now: Instant) {
        if self.sweep_at.is_some_and(|sweep_at| now < sweep_at) {
            return;
        }
        self.providers.retain(|_, models| {
            models.retain(|_, expires| {
                discard_expired(expires, now);
                !expires.is_empty()
            });
            !models.is_empty()
        });
        self.sweep_at = Some(now + WINDOW);
    }
}

fn discard_expired(expires: &mut VecDeque<Instant>, now: Instant) {
    while expires.front().is_some_and(|deadline| *deadline <= now) {
        expires.pop_front();
    }
}

#[cfg(test)]
mod tests {
    use super::{Duration, Instant, NonZeroU64, RateKey, RequestRate, WINDOW};
    use std::sync::Barrier;
    use std::thread;

    const KEY: RateKey<'static> = RateKey {
        provider: "gateway",
        wire_model: "wire-model",
    };

    fn rate(requests: u64) -> NonZeroU64 {
        NonZeroU64::new(requests).unwrap()
    }

    /// Rejects a table keyed on the provider or the wire model alone: two models of one provider,
    /// or one model reached through two providers, would spend each other's window.
    #[test]
    fn capacity_is_shared_by_the_provider_and_wire_model_pair() {
        let table = RequestRate::default();
        let now = Instant::now();
        let reserve = |key| table.reserve_with_clock(key, rate(1), || now);
        assert_eq!(reserve(KEY), Ok(()));
        let provider = KEY.provider.to_owned();
        let wire_model = KEY.wire_model.to_owned();
        assert_eq!(
            reserve(RateKey {
                provider: &provider,
                wire_model: &wire_model,
            }),
            Err(now + WINDOW)
        );
        assert_eq!(
            reserve(RateKey {
                provider: "another-gateway",
                ..KEY
            }),
            Ok(())
        );
        assert_eq!(
            reserve(RateKey {
                wire_model: "another-model",
                ..KEY
            }),
            Ok(())
        );
    }

    /// Rejects a window measured from the first reservation of a call, or one that expires a tick
    /// early: each admission holds its own slot for exactly a minute from the send it allows.
    #[test]
    fn each_reservation_expires_exactly_sixty_seconds_after_admission() {
        let table = RequestRate::default();
        let start = Instant::now();
        let later = start + Duration::from_secs(5);
        let sixty = Duration::from_secs(60);
        let reserve = |now| table.reserve_with_clock(KEY, rate(2), || now);
        assert_eq!(reserve(start), Ok(()));
        assert_eq!(reserve(later), Ok(()));
        assert_eq!(
            reserve(start + sixty - Duration::from_nanos(1)),
            Err(start + sixty)
        );
        assert_eq!(reserve(start + sixty), Ok(()));
        assert_eq!(reserve(start + sixty), Err(later + sixty));
        assert_eq!(reserve(later + sixty), Ok(()));
    }

    /// Rejects a table that waits for only the oldest reservation to expire after a rate decrease:
    /// more than one slot may need to expire before the new limit allows another request.
    #[test]
    fn a_lower_rate_waits_for_enough_reservations_to_expire() {
        let table = RequestRate::default();
        let start = Instant::now();
        let later = start + Duration::from_secs(5);
        let reserve = |now, limit| table.reserve_with_clock(KEY, rate(limit), || now);
        assert_eq!(reserve(start, 2), Ok(()));
        assert_eq!(reserve(later, 2), Ok(()));
        assert_eq!(reserve(later, 1), Err(later + WINDOW));
        assert_eq!(reserve(later + WINDOW, 1), Ok(()));
    }

    /// Rejects a table that keeps every key it has ever seen, or one whose sweep drops a key that
    /// still holds a live reservation.
    #[test]
    fn activity_on_another_key_removes_idle_providers() {
        let table = RequestRate::default();
        let start = Instant::now();
        let later = start + Duration::from_secs(5);
        let other = RateKey {
            provider: "another-gateway",
            ..KEY
        };
        let reserve = |key, now| table.reserve_with_clock(key, rate(1), || now);
        assert_eq!(reserve(KEY, start), Ok(()));
        assert_eq!(reserve(other, later), Ok(()));
        assert_eq!(reserve(other, start + WINDOW), Err(later + WINDOW));
        let state = table.state.lock().unwrap();
        assert!(!state.providers.contains_key(KEY.provider));
        assert!(state.providers.contains_key(other.provider));
    }

    /// All contenders see the same time, so no slot can expire between them.
    #[test]
    fn concurrent_contenders_cannot_oversubscribe_the_window() {
        const CONTENDERS: usize = 12;
        const LIMIT: usize = 3;
        let table = &RequestRate::default();
        let start = &Barrier::new(CONTENDERS);
        let now = Instant::now();
        thread::scope(|scope| {
            let contenders: Vec<_> = (0..CONTENDERS)
                .map(|_| {
                    scope.spawn(move || {
                        start.wait();
                        table.reserve_with_clock(KEY, rate(LIMIT as u64), || now)
                    })
                })
                .collect();
            let mut admitted = 0;
            for contender in contenders {
                match contender.join().unwrap() {
                    Ok(()) => admitted += 1,
                    Err(deadline) => assert_eq!(deadline, now + WINDOW),
                }
            }
            assert_eq!(admitted, LIMIT);
        });
    }
}
