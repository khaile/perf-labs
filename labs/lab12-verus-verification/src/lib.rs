//! Lab 12 – Kernel twins for Verus verification (perfbook Ch. 12).
//!
//! These are the plain-Rust twins of `verus/kernels.rs`: same functions,
//! no specifications. `cargo test` samples them; Verus proves the specs
//! in `verus/kernels.rs` for *all* inputs. Read the two files together:
//!
//! | Kernel                | From   | Verus proves                                  |
//! |-----------------------|--------|-----------------------------------------------|
//! | `debit_if_affordable` | Lab 04 | result equals the guarded spec, no overflow    |
//! | `shard_index`         | Lab 10 | the mask is exactly `hash % SHARD_COUNT`        |
//! | `count_in_shard`      | Lab 10 | the loop equals the recursive spec             |
//!
//! The duplication is deliberate (like every lab here): the Cargo
//! workspace must build with a stock toolchain, so the `verus!`-wrapped
//! copy lives outside it. Drift between the two is the lab's known
//! weak spot – in a real Verus project one file is both the spec and
//! the implementation.

/// Number of shards in Lab 10's store. A power of two, so routing can
/// use a mask instead of a remainder.
pub const SHARD_COUNT: u64 = 16;

/// Lab 04's transfer, reduced to one account: subtract `amount` only
/// when it is non-negative and affordable; otherwise leave the balance
/// untouched. The guard is exactly the overflow precondition.
pub fn debit_if_affordable(balance: i64, amount: i64) -> i64 {
    if amount >= 0 {
        if balance >= amount {
            balance - amount
        } else {
            balance
        }
    } else {
        balance
    }
}

/// Route a hash to a shard in `0..SHARD_COUNT` (Lab 10).
pub fn shard_index(hash: u64) -> u64 {
    hash & (SHARD_COUNT - 1)
}

/// Recursive reference spec for `count_in_shard`, mirroring the Verus
/// `spec fn` of the same name (there: `Seq<u64>`, here: a slice).
pub fn count_in_shard_spec(hashes: &[u64], shard: u64) -> u64 {
    match hashes.split_last() {
        None => 0,
        Some((last, rest)) => {
            count_in_shard_spec(rest, shard) + u64::from(last % SHARD_COUNT == shard)
        }
    }
}

/// How many of `hashes` route to `shard` (Lab 10), written as a loop so
/// Verus has invariants to check.
pub fn count_in_shard(hashes: &[u64], shard: u64) -> u64 {
    let mut count: u64 = 0;
    let mut i: usize = 0;
    while i < hashes.len() {
        if hashes[i] % SHARD_COUNT == shard {
            count += 1;
        }
        i += 1;
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shard_index_is_in_range_and_equals_remainder() {
        for h in [0u64, 1, 15, 16, 17, u64::MAX, 0xdead_beef] {
            assert!(shard_index(h) < SHARD_COUNT);
            assert_eq!(shard_index(h), h % SHARD_COUNT);
        }
    }

    #[test]
    fn debit_obeys_its_contract_at_the_edges() {
        assert_eq!(debit_if_affordable(100, 30), 70);
        assert_eq!(debit_if_affordable(100, 100), 0);
        assert_eq!(debit_if_affordable(100, 101), 100);
        assert_eq!(debit_if_affordable(100, -5), 100);
        assert_eq!(debit_if_affordable(i64::MAX, 0), i64::MAX);
        assert_eq!(debit_if_affordable(i64::MIN, 0), i64::MIN);
        assert_eq!(debit_if_affordable(i64::MAX, i64::MAX), 0);
        assert_eq!(debit_if_affordable(i64::MIN, i64::MAX), i64::MIN);
    }

    #[test]
    fn count_matches_spec_on_samples() {
        let cases: &[&[u64]] = &[
            &[],
            &[0],
            &[0, 16, 32, 1],
            &[15, 15, 15, 15],
            &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16],
        ];
        for &hashes in cases {
            for shard in 0..SHARD_COUNT {
                assert_eq!(
                    count_in_shard(hashes, shard),
                    count_in_shard_spec(hashes, shard),
                    "hashes={hashes:?} shard={shard}"
                );
            }
        }
    }

    #[test]
    fn count_matches_spec_exhaustively_on_short_inputs() {
        // All arrays of length <= 3 over 0..4: 1 + 4 + 16 + 64 cases.
        let mut buf: Vec<u64> = Vec::new();
        fn rec(buf: &mut Vec<u64>, len: usize, shard: u64) {
            assert_eq!(count_in_shard(buf, shard), count_in_shard_spec(buf, shard));
            if len == 0 {
                return;
            }
            for v in 0..4u64 {
                buf.push(v);
                rec(buf, len - 1, shard);
                buf.pop();
            }
        }
        for shard in 0..SHARD_COUNT {
            rec(&mut buf, 3, shard);
        }
    }

    #[test]
    fn count_matches_spec_on_pseudo_random_inputs() {
        // xorshift64* (Lab 09) – a fixed seed keeps the test reproducible.
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = || {
            state ^= state >> 12;
            state ^= state << 25;
            state ^= state >> 27;
            state.wrapping_mul(0x2545_f491_4f6c_dd1d)
        };
        let mut hashes = Vec::new();
        for _ in 0..200 {
            hashes.clear();
            let len = (next() % 17) as usize;
            for _ in 0..len {
                hashes.push(next());
            }
            for shard in 0..SHARD_COUNT {
                assert_eq!(count_in_shard(&hashes, shard), count_in_shard_spec(&hashes, shard));
            }
        }
    }
}
