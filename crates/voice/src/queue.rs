//! A bounded queue that says what happens when it is full.
//!
//! Every channel in the voice session uses it, so none can grow without limit when its consumer
//! is slower than its producer. The policy is the same for all of them:
//!
//! - An item whose [`Lane::droppable`] is true (microphone audio, playback audio, streaming text
//!   deltas) is dropped when the queue is full. The oldest droppable item goes first, so the queue
//!   keeps the freshest audio. If nothing queued is droppable, the incoming droppable item is the
//!   one dropped.
//! - Any other item (barge-in, close, tool results, state changes, errors) is never dropped. When
//!   the queue is full of such items, [`Queue::push`] returns [`PushError::Full`] and the producer
//!   ends the session with an error instead of losing the item.
//! - [`Queue::push_final`] ignores the bound, for the one closing event that must reach the
//!   consumer. The queue therefore never holds more than its bound plus the final items.
//! - An item whose [`Lane::urgent`] is true goes to the front, so a barge-in is not queued behind
//!   audio that a stalled network has not sent.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// How an item is treated when the queue is full or when it is queued.
pub(crate) trait Lane {
    /// Whether the item may be discarded to keep the queue within its bound.
    fn droppable(&self) -> bool;

    /// Whether the item is queued ahead of everything already waiting.
    fn urgent(&self) -> bool {
        false
    }
}

/// Why [`Queue::push`] did not queue an item that may not be dropped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PushError {
    /// The queue holds its bound of items that may not be dropped.
    Full,
    /// The queue was closed by [`Queue::close`].
    Closed,
}

struct State<T> {
    items: VecDeque<T>,
    closed: bool,
}

pub(crate) struct Queue<T> {
    bound: usize,
    state: Mutex<State<T>>,
    ready: Condvar,
    dropped: AtomicUsize,
}

impl<T: Lane> Queue<T> {
    pub(crate) fn new(bound: usize) -> Self {
        Self {
            bound,
            state: Mutex::new(State {
                items: VecDeque::new(),
                closed: false,
            }),
            ready: Condvar::new(),
            dropped: AtomicUsize::new(0),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State<T>> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Queue `item` within the bound, following the policy in the module documentation.
    pub(crate) fn push(&self, item: T) -> Result<(), PushError> {
        let mut state = self.lock();
        if state.closed {
            return Err(PushError::Closed);
        }
        if state.items.len() >= self.bound {
            if let Some(oldest) = state.items.iter().position(Lane::droppable) {
                state.items.remove(oldest);
                self.dropped.fetch_add(1, Ordering::Relaxed);
            } else if item.droppable() {
                self.dropped.fetch_add(1, Ordering::Relaxed);
                return Ok(());
            } else {
                return Err(PushError::Full);
            }
        }
        if item.urgent() {
            state.items.push_front(item);
        } else {
            state.items.push_back(item);
        }
        drop(state);
        self.ready.notify_one();
        Ok(())
    }

    /// Queue `item` past the bound, even after [`Queue::close`].
    pub(crate) fn push_final(&self, item: T) {
        self.lock().items.push_back(item);
        self.ready.notify_one();
    }

    pub(crate) fn pop(&self) -> Option<T> {
        self.lock().items.pop_front()
    }

    /// The next item, waiting up to `timeout` for one. `None` on timeout or when the queue is
    /// closed and empty.
    pub(crate) fn pop_wait(&self, timeout: Duration) -> Option<T> {
        let deadline = Instant::now() + timeout;
        let mut state = self.lock();
        loop {
            if let Some(item) = state.items.pop_front() {
                return Some(item);
            }
            if state.closed {
                return None;
            }
            let left = deadline.checked_duration_since(Instant::now())?;
            state = self
                .ready
                .wait_timeout(state, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// Refuse further [`Queue::push`] calls and wake a consumer waiting in [`Queue::pop_wait`].
    pub(crate) fn close(&self) {
        self.lock().closed = true;
        self.ready.notify_all();
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.lock().closed
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.lock().items.len()
    }

    /// How many droppable items have been discarded because the queue was full.
    #[cfg(test)]
    pub(crate) fn dropped(&self) -> usize {
        self.dropped.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, PartialEq, Eq)]
    enum Item {
        Audio(u32),
        Control(u32),
        Urgent,
    }

    impl Lane for Item {
        fn droppable(&self) -> bool {
            matches!(self, Self::Audio(_))
        }

        fn urgent(&self) -> bool {
            matches!(self, Self::Urgent)
        }
    }

    fn drain(queue: &Queue<Item>) -> Vec<Item> {
        std::iter::from_fn(|| queue.pop()).collect()
    }

    /// A full queue keeps the newest audio and drops the oldest, so a slow consumer hears current
    /// audio and memory stays at the bound however long the producer runs.
    #[test]
    fn full_queue_drops_the_oldest_audio_and_stays_within_its_bound() {
        let queue = Queue::new(4);
        for n in 0..1000 {
            queue.push(Item::Audio(n)).unwrap();
            assert!(queue.len() <= 4);
        }
        assert_eq!(
            drain(&queue),
            vec![
                Item::Audio(996),
                Item::Audio(997),
                Item::Audio(998),
                Item::Audio(999)
            ]
        );
        assert_eq!(queue.dropped(), 996);
    }

    /// Control items survive a flood of audio, and audio is dropped to make room for them.
    #[test]
    fn control_items_are_never_dropped_to_make_room_for_audio() {
        let queue = Queue::new(3);
        queue.push(Item::Control(1)).unwrap();
        queue.push(Item::Audio(1)).unwrap();
        queue.push(Item::Control(2)).unwrap();
        queue.push(Item::Control(3)).unwrap();
        queue.push(Item::Audio(2)).unwrap();
        assert_eq!(
            drain(&queue),
            vec![Item::Control(1), Item::Control(2), Item::Control(3)]
        );
    }

    /// A queue full of control items refuses the next one with an error rather than dropping any,
    /// and discards incoming audio.
    #[test]
    fn queue_full_of_control_items_refuses_control_and_discards_audio() {
        let queue = Queue::new(2);
        queue.push(Item::Control(1)).unwrap();
        queue.push(Item::Control(2)).unwrap();
        assert_eq!(queue.push(Item::Control(3)), Err(PushError::Full));
        assert_eq!(queue.push(Item::Audio(1)), Ok(()));
        assert_eq!(queue.dropped(), 1);
        assert_eq!(drain(&queue), vec![Item::Control(1), Item::Control(2)]);
    }

    /// An urgent item is delivered before audio that was queued earlier.
    #[test]
    fn urgent_item_is_queued_ahead_of_waiting_audio() {
        let queue = Queue::new(3);
        queue.push(Item::Audio(1)).unwrap();
        queue.push(Item::Audio(2)).unwrap();
        queue.push(Item::Audio(3)).unwrap();
        queue.push(Item::Urgent).unwrap();
        assert_eq!(queue.pop(), Some(Item::Urgent));
    }

    /// The closing item is delivered even when the bound is reached and the queue is closed.
    #[test]
    fn final_item_is_queued_past_the_bound_and_after_close() {
        let queue = Queue::new(1);
        queue.push(Item::Control(1)).unwrap();
        queue.close();
        assert_eq!(queue.push(Item::Control(2)), Err(PushError::Closed));
        queue.push_final(Item::Control(9));
        assert_eq!(drain(&queue), vec![Item::Control(1), Item::Control(9)]);
    }

    #[test]
    fn pop_wait_returns_when_an_item_arrives_and_when_closed() {
        let queue = std::sync::Arc::new(Queue::new(2));
        assert_eq!(queue.pop_wait(Duration::from_millis(10)), None);
        let producer = std::sync::Arc::clone(&queue);
        let thread = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            producer.push(Item::Control(7)).unwrap();
        });
        assert_eq!(
            queue.pop_wait(Duration::from_secs(5)),
            Some(Item::Control(7))
        );
        thread.join().unwrap();
        queue.close();
        assert_eq!(queue.pop_wait(Duration::from_secs(5)), None);
    }
}
