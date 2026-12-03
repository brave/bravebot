// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! A value that one side sets once and the other awaits.
//!
//! The client runs no executor of its own. An answer is set while a line is read, and the waker of
//! the task awaiting it is handed back to be woken once the client has let go of its state, so an
//! executor that polls on the waking thread never finds that state held.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll, Waker};

struct Slot<T> {
    value: Option<T>,
    waker: Option<Waker>,
}

/// The awaiting side.
pub struct Reply<T> {
    slot: Arc<Mutex<Slot<T>>>,
}

/// The setting side.
pub struct Answer<T> {
    slot: Arc<Mutex<Slot<T>>>,
}

pub fn channel<T>() -> (Answer<T>, Reply<T>) {
    let slot = Arc::new(Mutex::new(Slot {
        value: None,
        waker: None,
    }));
    (Answer { slot: slot.clone() }, Reply { slot })
}

impl<T> Answer<T> {
    /// Set the value, and return the waker of the task waiting for it, if one is.
    pub fn set(self, value: T) -> Option<Waker> {
        let mut slot = self.slot.lock().unwrap_or_else(PoisonError::into_inner);
        slot.value = Some(value);
        slot.waker.take()
    }
}

impl<T> Future for Reply<T> {
    type Output = T;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<T> {
        let mut slot = self.slot.lock().unwrap_or_else(PoisonError::into_inner);
        match slot.value.take() {
            Some(value) => Poll::Ready(value),
            None => {
                slot.waker = Some(context.waker().clone());
                Poll::Pending
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::task::Wake;

    struct Count(AtomicUsize);

    impl Wake for Count {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_reply_waits_until_its_answer_is_set_and_hands_back_the_waiting_tasks_waker() {
        let (answer, mut reply) = channel();
        let count = Arc::new(Count(AtomicUsize::new(0)));
        let waker = Waker::from(count.clone());
        let mut context = Context::from_waker(&waker);
        assert!(Pin::new(&mut reply).poll(&mut context).is_pending());
        let handed = answer.set(7);
        assert_eq!(
            count.0.load(Ordering::SeqCst),
            0,
            "the answer woke the task while it was being set"
        );
        handed.expect("the waker of the waiting task").wake();
        assert_eq!(count.0.load(Ordering::SeqCst), 1);
        assert_eq!(Pin::new(&mut reply).poll(&mut context), Poll::Ready(7));
    }
}
