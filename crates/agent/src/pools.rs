//! Named pools of slots that the tasks of every board in one host process share (DELEGATE-63).
//!
//! A pool is a name and a count the person's settings declare. A task of a board may name one pool,
//! and the driver starts the task only while it holds one of that pool's slots. A slot is a
//! scheduling fact and nothing else: it grants no capability, changes no dependency and is not
//! counted against the ceiling on running delegates.
//!
//! Nothing here reads content. The names come from boards that the gate compared with the declared
//! set, the counts from the person's settings, and the order from a counter the driver increments.
//!
//! A [`Ticket`] is one task's place in a pool's queue, and later its slot. The registry hands a slot
//! to the tickets in the order they were taken, and a ticket given a slot keeps it until the ticket
//! is dropped. Nothing returns a slot by calling for it: a delegate's run holds its ticket for as
//! long as it runs and drops it as its thread ends, whichever way it ended, so no route to an end
//! can be the one that forgot to, and a slot cannot be returned twice. A ticket dropped while still
//! waiting leaves the queue and is never given a slot.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};

/// The pools of one host process: what every session in it shares.
#[derive(Default)]
pub struct Pools {
    state: Mutex<Registry>,
}

#[derive(Default)]
struct Registry {
    /// The next ticket number, which is the order tickets were taken in.
    next: u64,
    pools: HashMap<String, Pool>,
}

#[derive(Default)]
struct Pool {
    /// The slots, as the settings of the most recent turn that named the pool said.
    capacity: usize,
    /// The tickets that hold a slot.
    granted: HashSet<u64>,
    /// The tickets waiting for one, oldest first.
    waiting: VecDeque<u64>,
}

impl Pool {
    /// Give a slot to each waiting ticket the capacity has room for, oldest first.
    fn promote(&mut self) {
        while self.granted.len() < self.capacity {
            let Some(next) = self.waiting.pop_front() else {
                return;
            };
            self.granted.insert(next);
        }
    }
}

static SHARED: LazyLock<Arc<Pools>> = LazyLock::new(|| Arc::new(Pools::default()));

impl Pools {
    /// The registry every turn of this process uses, so two boards in two sessions queue behind
    /// each other.
    pub fn shared() -> Arc<Self> {
        Arc::clone(&SHARED)
    }

    fn locked(&self) -> MutexGuard<'_, Registry> {
        // A thread that panicked holding the lock left counts that are still consistent: each
        // change below is one insert or one removal.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Take a place in the queue of the pool `name`, which holds `capacity` slots. The ticket holds
    /// a slot at once where one is free and nobody is ahead of it.
    ///
    /// `capacity` is the figure the caller's settings give, and the registry keeps the latest one
    /// it was given for the name. A pool whose capacity grows gives the new slots to the oldest
    /// waiters at once.
    pub fn ticket(self: &Arc<Self>, name: &str, capacity: u32) -> Ticket {
        let mut registry = self.locked();
        registry.next += 1;
        let id = registry.next;
        let pool = registry.pools.entry(name.to_string()).or_default();
        pool.capacity = usize::try_from(capacity).unwrap_or(usize::MAX);
        pool.waiting.push_back(id);
        pool.promote();
        Ticket {
            pools: Arc::clone(self),
            pool: name.to_string(),
            id,
        }
    }

    /// How many tickets of the pool `name` hold a slot and how many wait, for a person to be told
    /// which pool is full.
    pub fn usage(&self, name: &str) -> (usize, usize) {
        self.locked()
            .pools
            .get(name)
            .map_or((0, 0), |pool| (pool.granted.len(), pool.waiting.len()))
    }
}

/// One task's place in a pool: waiting for a slot, or holding one. Dropping it gives the slot back
/// or leaves the queue, and then gives the slot to the oldest waiter.
pub struct Ticket {
    pools: Arc<Pools>,
    pool: String,
    id: u64,
}

impl Ticket {
    /// The pool this ticket is for.
    pub fn pool(&self) -> &str {
        &self.pool
    }

    /// Whether the ticket holds a slot.
    pub fn holds_a_slot(&self) -> bool {
        self.pools
            .locked()
            .pools
            .get(&self.pool)
            .is_some_and(|pool| pool.granted.contains(&self.id))
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        let mut registry = self.pools.locked();
        let Some(pool) = registry.pools.get_mut(&self.pool) else {
            return;
        };
        if !pool.granted.remove(&self.id) {
            pool.waiting.retain(|waiting| *waiting != self.id);
        }
        pool.promote();
        if pool.granted.is_empty() && pool.waiting.is_empty() {
            registry.pools.remove(&self.pool);
        }
    }
}

impl std::fmt::Debug for Ticket {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ticket")
            .field("pool", &self.pool)
            .field("id", &self.id)
            .finish()
    }
}

/// What one turn holds of the pools: a ticket for each of its board's ready tasks that names a
/// pool, and the sentences still to be said to the planner about the tasks that wait.
///
/// Kept by the turn and gone with it, so a turn that ends or is stopped leaves every queue it was
/// in, and a board that is restored takes new tickets and queues behind what is there (DELEGATE-63).
pub struct TeamPools {
    pools: Arc<Pools>,
    /// The ticket of each task that is ready and names a pool, by task id.
    tickets: BTreeMap<String, Ticket>,
    /// The tasks the planner has been told wait, so each is said once while it waits.
    told: BTreeSet<String>,
    /// The tasks to tell the planner about at the next request: the task id and the pool.
    to_tell: Vec<(String, String)>,
    /// The tasks whose ticket held a slot when the driver's start pass last looked at it. A ticket
    /// that holds a slot and is not in this set was given one since, which is a reason to start it.
    seen_slotted: BTreeSet<String>,
}

impl TeamPools {
    pub fn new(pools: Arc<Pools>) -> Self {
        Self {
            pools,
            tickets: BTreeMap::new(),
            told: BTreeSet::new(),
            to_tell: Vec::new(),
            seen_slotted: BTreeSet::new(),
        }
    }

    /// Keep the tickets of the tasks in `waiting` and drop every other, so a task that started,
    /// failed or left the board gives up its place.
    pub fn keep_only(&mut self, waiting: &BTreeSet<&str>) {
        self.tickets
            .retain(|task, _| waiting.contains(task.as_str()));
        self.told.retain(|task| waiting.contains(task.as_str()));
        self.seen_slotted
            .retain(|task| waiting.contains(task.as_str()));
    }

    /// Whether the task `task` holds a slot of the pool `pool`, taking a place in the queue the
    /// first time it is asked about. A task that waits is noted to be told to the planner once.
    pub fn holds(&mut self, task: &str, pool: &str, capacity: u32) -> bool {
        // A board that replaced the one before it may reuse a task id for another pool or none, so a
        // ticket for a different pool is given up and the task queues again where it names a pool.
        if self
            .tickets
            .get(task)
            .is_some_and(|ticket| ticket.pool() != pool)
        {
            drop(self.take(task));
        }
        let ticket = self
            .tickets
            .entry(task.to_string())
            .or_insert_with(|| self.pools.ticket(pool, capacity));
        let holds = ticket.holds_a_slot();
        if holds {
            self.seen_slotted.insert(task.to_string());
        } else {
            self.seen_slotted.remove(task);
        }
        if !holds && self.told.insert(task.to_string()) {
            self.to_tell.push((task.to_string(), pool.to_string()));
        }
        holds
    }

    /// The ticket of the task `task`, for the delegate the driver starts to hold until it ends.
    pub fn take(&mut self, task: &str) -> Option<Ticket> {
        self.told.remove(task);
        self.seen_slotted.remove(task);
        self.tickets.remove(task)
    }

    /// Give a task's place back, where its start was refused for good.
    pub fn release(&mut self, task: &str) {
        drop(self.take(task));
    }

    /// Note every ticket that holds a slot now as one the start pass has looked at, for a pass that
    /// returns without asking about its tickets (a board held at a target of 0). A slot that comes
    /// after it is then a rise once, and a slot already held does not wake the wait again.
    pub fn mark_start_pass(&mut self) {
        self.seen_slotted = self
            .tickets
            .iter()
            .filter(|(_, ticket)| ticket.holds_a_slot())
            .map(|(task, _)| task.clone())
            .collect();
    }

    /// Whether a ticket of this turn was given a slot after the start pass last looked at it,
    /// whenever that was, including while a request to the planner was in flight. The pass is the
    /// baseline, so the answer is true once for each slot given and the wait it wakes ends in a pass
    /// that looks again.
    pub fn granted_since_start_pass(&self) -> bool {
        self.tickets
            .iter()
            .any(|(task, ticket)| !self.seen_slotted.contains(task) && ticket.holds_a_slot())
    }

    /// Whether any task of this turn waits for a slot.
    pub fn any_waits(&self) -> bool {
        self.tickets.values().any(|ticket| !ticket.holds_a_slot())
    }

    /// Whether this turn holds a place for any task that has not started, whether the place has a
    /// slot yet or not. A turn with one does not end, since the task is still to start.
    pub fn has_tickets(&self) -> bool {
        !self.tickets.is_empty()
    }

    /// The tasks to tell the planner about, each with its pool and how many slots the pool has in
    /// use, taken so each is said once.
    pub fn take_to_tell(&mut self) -> Vec<(String, String, usize)> {
        std::mem::take(&mut self.to_tell)
            .into_iter()
            .map(|(task, pool)| {
                let (in_use, _) = self.pools.usage(&pool);
                (task, pool, in_use)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pools() -> Arc<Pools> {
        Arc::new(Pools::default())
    }

    /// DELEGATE-63. A pool of two gives its slots to the first two tickets and holds the rest in the
    /// order they were taken, and each slot given back goes to the oldest waiter.
    ///
    /// Rejects: a pool that grants more than its count, one that serves waiters out of order, and
    /// one that does not pass a slot on when a ticket is dropped.
    #[test]
    fn slots_go_to_waiters_in_the_order_they_queued() {
        let pools = pools();
        let first = pools.ticket("build", 2);
        let second = pools.ticket("build", 2);
        let third = pools.ticket("build", 2);
        let fourth = pools.ticket("build", 2);
        assert_eq!(
            [
                first.holds_a_slot(),
                second.holds_a_slot(),
                third.holds_a_slot(),
                fourth.holds_a_slot()
            ],
            [true, true, false, false]
        );
        assert_eq!(pools.usage("build"), (2, 2));
        drop(first);
        assert_eq!(
            [third.holds_a_slot(), fourth.holds_a_slot()],
            [true, false],
            "the slot went to the younger waiter"
        );
        drop(second);
        assert!(fourth.holds_a_slot());
        assert_eq!(pools.usage("build"), (2, 0));
    }

    /// DELEGATE-63. A ticket dropped while it waits never holds a slot, and the waiters behind it
    /// are served as if it had not queued. Pools do not share slots.
    ///
    /// Rejects: a cancelled waiter that is later given a slot, which would start a task nobody
    /// wants, and a queue that counts a dropped ticket.
    #[test]
    fn a_waiter_that_is_dropped_never_holds_a_slot_and_pools_are_apart() {
        let pools = pools();
        let held = pools.ticket("simulator", 1);
        let cancelled = pools.ticket("simulator", 1);
        let behind = pools.ticket("simulator", 1);
        let other = pools.ticket("build", 1);
        assert!(other.holds_a_slot(), "a full pool held back another");
        drop(cancelled);
        assert!(!behind.holds_a_slot());
        drop(held);
        assert!(behind.holds_a_slot());
        assert_eq!(pools.usage("simulator"), (1, 0));
    }

    /// DELEGATE-63. A pool that is emptied is forgotten, and a ticket taken after it holds a slot
    /// at once: nothing leaks from earlier tickets.
    ///
    /// Rejects: a release that does not lower the count of slots held.
    #[test]
    fn capacity_is_not_leaked_by_tickets_that_came_and_went() {
        let pools = pools();
        for _ in 0..5 {
            let ticket = pools.ticket("gpu", 1);
            assert!(ticket.holds_a_slot());
        }
        assert_eq!(pools.usage("gpu"), (0, 0));
        assert!(pools.ticket("gpu", 1).holds_a_slot());
    }

    /// DELEGATE-63. A ticket held by a thread that panics is given back as the thread unwinds, and
    /// the oldest waiter holds its slot. A delegate whose thread dies is one of the ways a run ends.
    ///
    /// Rejects: a release that is a call the end of a run has to make, which a panic skips.
    #[test]
    #[expect(clippy::panic, reason = "a delegate's thread can die")]
    fn a_slot_is_given_back_when_the_thread_holding_it_panics() {
        let pools = pools();
        let held = pools.ticket("build", 1);
        let waiter = pools.ticket("build", 1);
        assert!(!waiter.holds_a_slot());
        let ended = std::thread::spawn(move || {
            let _held = held;
            panic!("the delegate's thread died");
        })
        .join();
        assert!(ended.is_err(), "the thread did not panic");
        assert!(waiter.holds_a_slot(), "a panicking holder kept its slot");
        assert_eq!(pools.usage("build"), (1, 0));
    }

    /// DELEGATE-63. A turn's tickets are kept only for the tasks that still wait, and a ticket taken
    /// out for a started task is the one that held the slot.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_turn_gives_up_the_place_of_a_task_that_is_no_longer_waiting() {
        let pools = pools();
        let held = pools.ticket("build", 1);
        let mut team = TeamPools::new(Arc::clone(&pools));
        assert!(!team.holds("a", "build", 1));
        assert!(team.any_waits());
        assert_eq!(
            team.take_to_tell(),
            [("a".to_string(), "build".to_string(), 1)]
        );
        assert!(!team.holds("a", "build", 1));
        assert!(team.take_to_tell().is_empty(), "a task was told twice");
        team.keep_only(&BTreeSet::new());
        assert_eq!(pools.usage("build"), (1, 0));
        drop(held);
        assert!(!team.any_waits());
        assert!(team.holds("b", "build", 1));
        assert!(
            !team.granted_since_start_pass(),
            "a slot the pass has just looked at woke the wait"
        );
        let ticket = team.take("b").expect("b's ticket");
        assert!(ticket.holds_a_slot());
        assert_eq!(pools.usage("build"), (1, 0));
        drop(ticket);
        assert_eq!(pools.usage("build"), (0, 0));
    }

    /// DELEGATE-63. A slot given to a waiting ticket after the start pass looked at it is seen as
    /// given, and it is seen once the pass has looked again.
    ///
    /// Rejects: a baseline read after the slot came, and a wake that stays true for a slot the pass
    /// has already seen. How the driver uses the answer is not shown by this test.
    #[test]
    fn a_slot_given_after_the_start_pass_is_seen_once() {
        let pools = pools();
        let held = pools.ticket("build", 1);
        let mut team = TeamPools::new(Arc::clone(&pools));
        assert!(!team.holds("a", "build", 1));
        assert!(!team.granted_since_start_pass(), "nothing was given yet");
        drop(held);
        assert!(
            team.granted_since_start_pass(),
            "a slot given after the pass was not seen"
        );
        team.mark_start_pass();
        assert!(
            !team.granted_since_start_pass(),
            "a slot the pass has looked at woke the wait again"
        );
        assert!(team.holds("a", "build", 1));
        assert!(!team.granted_since_start_pass());
    }

    /// DELEGATE-63. A board that replaces another and reuses a task id for a task naming another
    /// pool does not keep the old board's place in the queue.
    ///
    /// Rejects: a ticket kept by task id alone, which would start the task on a slot of the wrong
    /// pool. A reuse of the id for a task with no pool is handled by the driver's `keep_only` over
    /// the ready tasks that name a pool, and
    /// `a_replacement_board_reusing_a_waiting_tasks_id_for_a_task_with_no_pool_gives_the_place_up`
    /// in `tests/team_board.rs` runs it.
    #[test]
    fn a_task_id_reused_for_another_pool_takes_a_new_place() {
        let pools = pools();
        let held = pools.ticket("simulator", 1);
        let mut team = TeamPools::new(Arc::clone(&pools));
        assert!(!team.holds("a", "simulator", 1));
        assert_eq!(pools.usage("simulator"), (1, 1));
        assert!(
            team.holds("a", "build", 1),
            "the task kept the old pool's place"
        );
        assert_eq!(pools.usage("simulator"), (1, 0));
        assert_eq!(pools.usage("build"), (1, 0));
        drop(held);
    }
}
