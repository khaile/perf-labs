//! Lab 05 — Deferred processing (perfbook Ch. 9).
//!
//! Two mechanisms, one idea: *do work later, at a safe point*.
//!
//!  A. Thread pool (§9.6-style work queues): producers submit jobs,
//!     workers execute each exactly once; dropping the pool joins it.
//!     This is "defer the computation, parallelize the queue".
//!
//!  B. Grace-period callbacks (§9.3/9.4): a callback deferred while
//!     readers are active must not run until they unregister — the
//!     same shape as `call_rcu` waiting out a grace period before
//!     freeing/reusing memory. Here "safe" means "no reader active",
//!     and `run_ready` is the explicit grace-period boundary.

use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;

// --- A. Thread pool --------------------------------------------------

type Job = Box<dyn FnOnce() + Send + 'static>;

struct ThreadPool {
    sender: Option<mpsc::Sender<Job>>,
    workers: Vec<thread::JoinHandle<()>>,
}

impl ThreadPool {
    fn new(n_workers: usize) -> Self {
        let (tx, rx) = mpsc::channel::<Job>();
        let rx = Arc::new(Mutex::new(rx));
        let mut workers = Vec::with_capacity(n_workers);
        for _ in 0..n_workers {
            let rx = Arc::clone(&rx);
            workers.push(thread::spawn(move || {
                loop {
                    // Block on recv while holding the receiver lock (only one
                    // worker waits at a time); execute with the lock released.
                    let job = {
                        let lock = rx.lock().unwrap();
                        lock.recv()
                    };
                    match job {
                        Ok(job) => job(),
                        Err(_) => break, // channel closed: pool is shutting down
                    }
                }
            }));
        }
        Self {
            sender: Some(tx),
            workers,
        }
    }

    fn execute<F: FnOnce() + Send + 'static>(&self, f: F) {
        self.sender.as_ref().unwrap().send(Box::new(f)).unwrap();
    }
}

impl Drop for ThreadPool {
    fn drop(&mut self) {
        drop(self.sender.take()); // close the channel → workers exit after draining
        for h in self.workers.drain(..) {
            let _ = h.join();
        }
    }
}

// --- B. Grace-period deferred callbacks ------------------------------

#[derive(Default)]
struct GraceQueue {
    active: Mutex<HashSet<usize>>,
    pending: Mutex<VecDeque<Box<dyn FnOnce() + Send>>>,
}

impl GraceQueue {
    fn new() -> Self {
        Self::default()
    }

    /// Reader enters a "read-side critical section" (cf. rcu_read_lock).
    fn reader_enter(&self, id: usize) {
        self.active.lock().unwrap().insert(id);
    }

    /// Reader leaves; if it was the last one, pending work becomes runnable.
    fn reader_exit(&self, id: usize) -> usize {
        self.active.lock().unwrap().remove(&id);
        self.run_ready()
    }

    /// Defer `f` until no readers are active (cf. call_rcu).
    fn defer<F: FnOnce() + Send + 'static>(&self, f: F) {
        self.pending.lock().unwrap().push_back(Box::new(f));
    }

    /// The grace-period boundary: run everything iff the active set is
    /// empty. Returns how many callbacks ran. In kernel RCU this is
    /// where the grace period is detected; here it is explicit because
    /// the lab's readers are explicit threads, not QSBR quiescent states.
    fn run_ready(&self) -> usize {
        if !self.active.lock().unwrap().is_empty() {
            return 0;
        }
        let ready: Vec<_> = self.pending.lock().unwrap().drain(..).collect();
        let n = ready.len();
        for job in ready {
            job();
        }
        n
    }

    fn pending_len(&self) -> usize {
        self.pending.lock().unwrap().len()
    }
}

fn main() {
    let pool = ThreadPool::new(4);
    let counter = Arc::new(AtomicUsize::new(0));
    for _ in 0..1_000 {
        let c = Arc::clone(&counter);
        pool.execute(move || {
            c.fetch_add(1, Ordering::Relaxed);
        });
    }
    drop(pool); // joins all workers
    println!(
        "pool: {} jobs executed (expect 1000)",
        counter.load(Ordering::Relaxed)
    );

    let grace = GraceQueue::new();
    let ran = Arc::new(AtomicBool::new(false));
    grace.reader_enter(1);
    let ran2 = Arc::clone(&ran);
    grace.defer(move || ran2.store(true, Ordering::Relaxed));
    println!(
        "grace: with reader active, ran={} pending={}",
        grace.run_ready(),
        grace.pending_len()
    );
    grace.reader_exit(1);
    println!(
        "grace: after exit, ran={} pending={}",
        ran.load(Ordering::Relaxed),
        grace.pending_len()
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pool_runs_every_job_exactly_once() {
        let counter = Arc::new(AtomicUsize::new(0));
        {
            let pool = ThreadPool::new(4);
            for _ in 0..500 {
                let c = Arc::clone(&counter);
                pool.execute(move || {
                    c.fetch_add(1, Ordering::Relaxed);
                });
            }
        } // drop joins workers
        assert_eq!(counter.load(Ordering::Relaxed), 500);
    }

    #[test]
    fn pool_jobs_all_finish_before_drop_returns() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let pool = ThreadPool::new(2);
        for i in 0..50 {
            let s = Arc::clone(&seen);
            pool.execute(move || s.lock().unwrap().push(i));
        }
        drop(pool);
        assert_eq!(seen.lock().unwrap().len(), 50);
    }

    #[test]
    fn deferred_callback_waits_for_last_reader() {
        let grace = GraceQueue::new();
        let flag = Arc::new(AtomicBool::new(false));
        grace.reader_enter(7);
        grace.reader_enter(9);
        let f = Arc::clone(&flag);
        grace.defer(move || f.store(true, Ordering::Relaxed));

        assert_eq!(grace.run_ready(), 0);
        assert!(!flag.load(Ordering::Relaxed));

        assert_eq!(grace.reader_exit(7), 0, "one reader remains");
        assert!(!flag.load(Ordering::Relaxed));

        assert_eq!(grace.reader_exit(9), 1, "grace period over");
        assert!(flag.load(Ordering::Relaxed));
        assert_eq!(grace.pending_len(), 0);
    }

    #[test]
    fn defer_without_readers_runs_immediately_at_boundary() {
        let grace = GraceQueue::new();
        let flag = Arc::new(AtomicBool::new(false));
        let f = Arc::clone(&flag);
        grace.defer(move || f.store(true, Ordering::Relaxed));
        assert_eq!(grace.run_ready(), 1);
        assert!(flag.load(Ordering::Relaxed));
    }
}
