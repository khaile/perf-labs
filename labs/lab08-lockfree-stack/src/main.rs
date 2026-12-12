//! Lab 08 – Treiber lock-free stack (perfbook Ch. 10, §14.2; ABA §10.3.2).
//!
//! The classic CAS-loop stack:
//!   push: read head, link new node to it, CAS head := new node.
//!   pop:  read head + head.next, CAS head := next; winner owns the node.
//!
//! The teaching twist is reclamation. A textbook C pop frees the node
//! immediately – unsafe if another thread is still looking at it, and
//! it reopens the ABA problem (head address reused by a new node makes
//! a stale CAS succeed wrongly). Here popped nodes are *retired* into a
//! list (Lab 05's deferred processing; Ch. 9) and only freed in `Drop`,
//! when no thread can reference the stack. Addresses are never reused
//! while the stack lives, so ABA cannot occur and every dereference of
//! a head we observed stays valid. Slow readers may spin on a retired
//! head, fail their CAS, reload, and progress – eventual, not immediate.
//!
//! SAFETY CONTRACT (the whole unsafe surface):
//!   * A node is dereferenced only while it is linked in the stack or
//!     retired-not-freed, i.e. its allocation is alive.
//!   * `value`/`next` of a retired node are never written again.
//!   * After a successful pop-CAS the node is unlinked; only the winner
//!     reads its `value`, and no other thread can link it back, because
//!     push only links freshly allocated nodes.
//!   * `Drop` runs only when no `&Stack` borrow can exist (scoped
//!     threads joined), so freeing the chain + retired list is exclusive.

use std::ptr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicPtr, Ordering};
use std::thread;

struct Node {
    value: u64,
    next: *mut Node,
}

struct Stack {
    head: AtomicPtr<Node>,
    retired: Mutex<Vec<*mut Node>>,
}

// SAFETY: all shared access goes through `head` atomics or the retired
// mutex; node pointees are only accessed per the contract above.
unsafe impl Send for Stack {}
unsafe impl Sync for Stack {}

impl Stack {
    fn new() -> Self {
        Self {
            head: AtomicPtr::new(ptr::null_mut()),
            retired: Mutex::new(Vec::new()),
        }
    }

    fn push(&self, value: u64) {
        // SAFETY: fresh allocation, exclusively ours until the CAS publishes it.
        let node = Box::into_raw(Box::new(Node {
            value,
            next: ptr::null_mut(),
        }));
        loop {
            let head = self.head.load(Ordering::Acquire);
            // SAFETY: unpublished node – no other thread can reach it yet.
            unsafe { (*node).next = head };
            if self
                .head
                .compare_exchange_weak(head, node, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                return;
            }
            std::hint::spin_loop();
        }
    }

    fn pop(&self) -> Option<u64> {
        loop {
            let head = self.head.load(Ordering::Acquire);
            if head.is_null() {
                return None;
            }
            // SAFETY: `head` came from the atomic; its allocation cannot
            // have been freed (retired nodes live until Drop), so even if
            // a concurrent pop unlinks it first, reading `next` is valid.
            let next = unsafe { (*head).next };
            if self
                .head
                .compare_exchange_weak(head, next, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                // SAFETY: we won the CAS – the node is unlinked and only
                // we can reach it now; retired-not-freed keeps it alive.
                let value = unsafe { (*head).value };
                self.retired.lock().unwrap().push(head);
                return Some(value);
            }
            std::hint::spin_loop();
        }
    }

    fn retired_len(&self) -> usize {
        self.retired.lock().unwrap().len()
    }
}

impl Drop for Stack {
    fn drop(&mut self) {
        // SAFETY: Drop runs with &mut self; no thread can hold &Stack.
        let mut cur = self.head.load(Ordering::Relaxed);
        while !cur.is_null() {
            let next = unsafe { (*cur).next };
            unsafe { drop(Box::from_raw(cur)) };
            cur = next;
        }
        if let Ok(mut retired) = self.retired.lock() {
            for p in retired.drain(..) {
                unsafe { drop(Box::from_raw(p)) };
            }
        }
    }
}

fn main() {
    let stack = Stack::new();
    thread::scope(|s| {
        for t in 0..4u64 {
            let st = &stack;
            s.spawn(move || {
                for i in 0..1_000 {
                    st.push(t * 1_000 + i);
                }
            });
        }
    });
    println!("pushed 4000 values; retired={}", stack.retired_len());

    let popped: Vec<u64> = thread::scope(|s| {
        let mut hs = Vec::new();
        for _ in 0..4 {
            let st = &stack;
            hs.push(s.spawn(move || {
                let mut mine = Vec::new();
                while let Some(v) = st.pop() {
                    mine.push(v);
                }
                mine
            }));
        }
        hs.into_iter()
            .map(|h| h.join().unwrap())
            .collect::<Vec<_>>()
    })
    .into_iter()
    .flatten()
    .collect();
    let mut sorted = popped.clone();
    sorted.sort_unstable();
    let expect: Vec<u64> = (0..4_000).collect();
    println!(
        "popped {} values, exactly-once: {}",
        popped.len(),
        sorted == expect
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sequential_stack_is_lifo() {
        let st = Stack::new();
        st.push(1);
        st.push(2);
        st.push(3);
        assert_eq!(st.pop(), Some(3));
        assert_eq!(st.pop(), Some(2));
        assert_eq!(st.pop(), Some(1));
        assert_eq!(st.pop(), None);
    }

    #[test]
    fn concurrent_push_pop_is_exactly_once() {
        let st = Stack::new();
        thread::scope(|s| {
            for t in 0..4u64 {
                let st = &st;
                s.spawn(move || {
                    for i in 0..1_000 {
                        st.push(t * 1_000 + i);
                    }
                });
            }
        });
        let mut all: Vec<u64> = thread::scope(|s| {
            let mut hs = Vec::new();
            for _ in 0..4 {
                let st = &st;
                hs.push(s.spawn(move || {
                    let mut mine = Vec::new();
                    while let Some(v) = st.pop() {
                        mine.push(v);
                    }
                    mine
                }));
            }
            hs.into_iter()
                .map(|h| h.join().unwrap())
                .collect::<Vec<_>>()
        })
        .into_iter()
        .flatten()
        .collect();
        all.sort_unstable();
        assert_eq!(all, (0..4_000).collect::<Vec<_>>());
        assert_eq!(st.retired_len(), 4_000);
    }

    #[test]
    fn concurrent_push_and_pop_conserves_values() {
        // Values popped early + values drained at the end == everything pushed.
        let st = Stack::new();
        let mut early: Vec<u64> = thread::scope(|s| {
            let mut pushers = Vec::new();
            for t in 0..2u64 {
                let st = &st;
                pushers.push(s.spawn(move || {
                    for i in 0..2_000 {
                        st.push(t * 2_000 + i);
                    }
                }));
            }
            let mut poppers = Vec::new();
            for _ in 0..2 {
                let st = &st;
                poppers.push(s.spawn(move || {
                    let mut mine = Vec::new();
                    for _ in 0..1_000 {
                        if let Some(v) = st.pop() {
                            mine.push(v);
                        }
                    }
                    mine
                }));
            }
            for h in pushers {
                h.join().unwrap();
            }
            poppers
                .into_iter()
                .flat_map(|h| h.join().unwrap())
                .collect::<Vec<u64>>()
        });
        while let Some(v) = st.pop() {
            early.push(v);
        }
        early.sort_unstable();
        assert_eq!(early, (0..4_000).collect::<Vec<_>>());
    }
}
