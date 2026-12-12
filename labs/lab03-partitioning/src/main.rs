//! Lab 03 – Partitioning (perfbook Ch. 6).
//!
//! Three faces of §6.1/6.3:
//!  A. Data ownership: disjoint `chunks_mut` – no locks at all.
//!  B. Work partitioning: a shared double-ended queue; workers steal
//!     from either end (the book's deque exercise, §6.1.2). The lock is
//!     held only for the pop, i.e. the parallel fastpath of §6.4.1.
//!  C. Dining philosophers (§6.1.1): chopsticks are mutexes; picking
//!     them up in global index order breaks the circular-wait cycle.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::thread;

// --- A. Disjoint ownership -------------------------------------------

/// Transform each element in place. `chunks_mut` splits the slice into
/// disjoint mutable pieces – the borrow checker *proves* no aliasing,
/// so no synchronization is needed. This is data ownership (§6.3.4).
fn double_in_place(data: &mut [i64]) {
    thread::scope(|s| {
        for chunk in data.chunks_mut(1024) {
            s.spawn(move || {
                for x in chunk.iter_mut() {
                    *x = *x * 2 + 1;
                }
            });
        }
    });
}

// --- B. Double-ended work queue --------------------------------------

/// Process every item exactly once by popping from either end.
fn process_deque(items: Vec<i64>, n_workers: usize) -> Vec<i64> {
    let queue = Mutex::new(VecDeque::from(items));
    let results: Vec<Vec<i64>> = thread::scope(|s| {
        let mut handles = Vec::new();
        for worker in 0..n_workers {
            let q = &queue;
            handles.push(s.spawn(move || {
                let mut mine = Vec::new();
                loop {
                    // Hold the lock only for the pop (parallel fastpath).
                    let next = {
                        let mut g = q.lock().unwrap();
                        if worker % 2 == 0 {
                            g.pop_front()
                        } else {
                            g.pop_back()
                        }
                    };
                    match next {
                        Some(v) => mine.push(v * 10),
                        None => break,
                    }
                }
                mine
            }));
        }
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    // merge() in the C book is now: concatenate owned Vec results (Ch. 8).
    results.into_iter().flatten().collect()
}

// --- C. Dining philosophers ------------------------------------------

/// Each philosopher eats `meals` times, then returns its count by value.
/// Chopstick order: always take the lower-indexed stick first. A cycle
/// in the wait-for graph would require indices to strictly increase
/// around the ring and wrap – impossible, so deadlock cannot occur.
fn dine(n: usize, meals: usize) -> Vec<usize> {
    let chopsticks: Vec<Mutex<()>> = (0..n).map(|_| Mutex::new(())).collect();
    thread::scope(|s| {
        let mut handles = Vec::new();
        for seat in 0..n {
            let sticks = &chopsticks;
            handles.push(s.spawn(move || {
                let mut ate = 0usize;
                for _ in 0..meals {
                    let (first, second) = if seat < (seat + 1) % n {
                        (seat, (seat + 1) % n)
                    } else {
                        ((seat + 1) % n, seat) // seat == n-1: left stick is 0
                    };
                    let _g1 = sticks[first].lock().unwrap();
                    let _g2 = sticks[second].lock().unwrap();
                    // "eating": guards released at end of iteration
                    ate += 1;
                }
                ate
            }));
        }
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    })
}

fn main() {
    let mut data: Vec<i64> = (0..100_000).collect();
    double_in_place(&mut data);
    println!(
        "A ownership: data[0..5] = {:?} (expect [1, 3, 5, 7, 9])",
        &data[0..5]
    );

    let items: Vec<i64> = (0..10_000).collect();
    let out = process_deque(items, 4);
    let sum: i64 = out.iter().sum();
    println!(
        "B deque:     {} items out, sum={sum} (expect 499950000)",
        out.len()
    );

    let meals = dine(5, 200);
    println!("C philosophers ate: {meals:?} (all equal, no deadlock)");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunks_are_each_transformed_once() {
        let mut data: Vec<i64> = (0..5_000).collect();
        double_in_place(&mut data);
        for (i, v) in data.iter().enumerate() {
            assert_eq!(*v, i as i64 * 2 + 1);
        }
    }

    #[test]
    fn deque_processes_every_item_exactly_once() {
        let items: Vec<i64> = (0..1_000).collect();
        let mut out = process_deque(items, 4);
        out.sort_unstable();
        let expect: Vec<i64> = (0..1_000).map(|x| x * 10).collect();
        assert_eq!(out, expect);
    }

    #[test]
    fn philosophers_all_eat_and_finish() {
        assert_eq!(dine(5, 30), vec![30; 5]);
        assert_eq!(dine(2, 10), vec![10; 2]);
    }
}
