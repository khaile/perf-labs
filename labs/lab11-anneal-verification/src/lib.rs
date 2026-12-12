//! Lab 11 – Scalar kernels for Anneal verification (perfbook Ch. 12).
//!
//! These four functions are lifted from earlier labs and rewritten as
//! pure, total, scalar kernels – the subset Anneal's Profile v1 /
//! `Anneal.AiPcc` auto-prover supports (see `anneal/` and the README):
//!
//! | Kernel | Source lab | Fault risk being excluded |
//! |---|---|---
//! | `xorshift64star_step` | Lab 09 RNG | shift-by-≥64, overflow panic |
//! | `fnv1a_step`          | Lab 10 hash | overflow panic on multiply |
//! | `shard_index`         | Lab 10 routing | remainder fault (avoided via mask) |
//! | `debit_if_affordable`| Lab 04 transfer | signed overflow/underflow |
//!
//! Everything is deliberately boring: no pointers, no allocation, no
//! loops, no calls between kernels. That is not a limitation of the
//! lab – it is the current alpha boundary of the verifier, documented
//! in the README. Concurrency, atomics, and the Lab 08 stack are
//! *outside* that boundary today; Ch. 12's formal story for them is
//! model checking (Lab 09), with Anneal covering the arithmetic core.

/// Number of shards in Lab 10's store. A power of two, so routing can
/// use a mask instead of a remainder (see `shard_index`).
pub const SHARD_COUNT: u64 = 16;

/// FNV-1a prime (Lab 10). Odd, so multiplication is invertible mod 2^64.
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

/// One xorshift64* step (Lab 09's `Rng::next_u64` inner function).
/// Contract (from Lab 09's tests): `step(0) == 0`, deterministic, and
/// defined for every input – shifts are by constants < 64 and the
/// final multiply is the low 64 bits of the full product, computed by
/// widening to `u128` (which cannot overflow: factors are < 2^64).
/// The widening form is deliberate: `wrapping_mul` lowers to a MIR
/// call, which Anneal's acyclic prover rejects (see README).
pub fn xorshift64star_step(mut x: u64) -> u64 {
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    (x as u128 * 0x2545_F491_4F6C_DD1D_u128) as u64
}

/// One FNV-1a step over a byte-valued `byte` (0..=255 by the caller's
/// contract; the function is total on all `u64` inputs).
pub fn fnv1a_step(hash: u64, byte: u64) -> u64 {
    // Low 64 bits of the full product (see xorshift64star_step).
    ((hash ^ byte) as u128 * FNV_PRIME as u128) as u64
}

/// Route a hash to a shard in `0..SHARD_COUNT` (Lab 10).
/// `SHARD_COUNT` is a power of two, so masking with `SHARD_COUNT - 1`
/// is exactly `hash % SHARD_COUNT` – with no remainder operation and
/// therefore no remainder-by-zero assert for the prover to discharge.
pub fn shard_index(hash: u64) -> u64 {
    hash & (SHARD_COUNT - 1)
}

/// Lab 04's transfer, reduced to one account: subtract `amount` only
/// when it is non-negative and affordable; otherwise leave the balance
/// untouched. The guard is exactly the overflow precondition –
/// inside the branch, `0 <= amount <= balance`, so the subtraction
/// lands in `[0, i64::MAX]` and cannot overflow for *any* inputs.
pub fn debit_if_affordable(balance: i64, amount: i64) -> i64 {
    // Nested guards rather than `&&`: identical semantics, and the
    // shape Anneal's acyclic prover accepts (see README).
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xorshift_zero_is_fixed_point_and_step_is_deterministic() {
        assert_eq!(xorshift64star_step(0), 0);
        assert_eq!(xorshift64star_step(12345), xorshift64star_step(12345));
        assert_ne!(xorshift64star_step(1), xorshift64star_step(2));
    }

    #[test]
    fn fnv1a_step_matches_lab10_definition() {
        // FNV offset basis folded with 'a' (0x61) – recomputed here
        // independently with u128 masking instead of wrapping_mul.
        let basis: u128 = 0xcbf2_9ce4_8422_2325;
        let expect = ((basis ^ 0x61) * 0x0000_0100_0000_01b3) & 0xffff_ffff_ffff_ffff;
        assert_eq!(
            fnv1a_step(0xcbf2_9ce4_8422_2325, b'a' as u64) as u128,
            expect
        );
    }

    #[test]
    fn shard_index_is_in_range_and_periodic() {
        for h in [0u64, 1, 15, 16, 17, u64::MAX, 0xdead_beef] {
            assert!(shard_index(h) < SHARD_COUNT);
            assert_eq!(shard_index(h), h % 16);
        }
        assert_eq!(shard_index(16), shard_index(0));
    }

    #[test]
    fn debit_obeys_its_contract_at_the_edges() {
        assert_eq!(debit_if_affordable(100, 30), 70);
        assert_eq!(debit_if_affordable(100, 100), 0);
        assert_eq!(
            debit_if_affordable(100, 101),
            100,
            "unaffordable: unchanged"
        );
        assert_eq!(
            debit_if_affordable(100, -5),
            100,
            "negative amount: unchanged"
        );
        assert_eq!(debit_if_affordable(i64::MAX, 0), i64::MAX);
        assert_eq!(debit_if_affordable(i64::MIN, 0), i64::MIN);
        assert_eq!(debit_if_affordable(i64::MIN, i64::MAX), i64::MIN);
        assert_eq!(debit_if_affordable(0, i64::MIN), 0);
    }
}
