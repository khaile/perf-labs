//! Lab 12 – Deductive verification with Verus (perfbook Ch. 12).
//!
//! This file is checked by Verus, not by Cargo: `cargo test` runs the
//! plain-Rust twins in `src/lib.rs`, while `scripts/verus-verify.sh`
//! downloads the pinned Verus release and checks the specs below.
//!
//! Three kernels, three ideas:
//!
//! | Kernel                | From    | Idea                                          |
//! |-----------------------|---------|-----------------------------------------------|
//! | `debit_if_affordable` | Lab 04  | contracts + arithmetic safety                 |
//! | `shard_index_mask`    | Lab 10  | bit-vector reasoning with `by (bit_vector)`   |
//! | `count_in_shard`      | Lab 10  | loop invariants, a recursive spec, a lemma    |

use vstd::prelude::*;

verus! {

/// Number of shards in Lab 10's store.
pub const SHARD_COUNT: u64 = 16;

// ---------------------------------------------------------------------
// 1. Contracts and overflow: Lab 04's guarded transfer
// ---------------------------------------------------------------------

/// The functional spec, as a `spec fn`: total, mathematical
/// arithmetic (`int`), no overflow checks. The `as i64` is exact
/// whenever the branch is taken (0 <= amount <= balance <= i64::MAX).
spec fn debit_spec(balance: i64, amount: i64) -> i64 {
    if 0 <= amount && amount <= balance {
        (balance - amount) as i64
    } else {
        balance
    }
}

/// Lab 04's transfer, reduced to one account: subtract `amount` only
/// when it is non-negative and affordable.
///
/// The interesting part is what is *not* written: there is no
/// `requires` clause, yet `balance - amount` does not panic. Verus
/// proves the subtraction safe from the branch guards alone – inside
/// the inner branch, `0 <= amount <= balance`, so the result lands in
/// `[0, i64::MAX]`. The postcondition then states the full functional
/// behavior, not just safety.
fn debit_if_affordable(balance: i64, amount: i64) -> (r: i64)
    ensures
        r == debit_spec(balance, amount),
        r <= balance,
        balance >= 0 ==> r >= 0,
{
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

// ---------------------------------------------------------------------
// 2. Bit-vector reasoning: Lab 10's shard routing
// ---------------------------------------------------------------------

/// Route a hash to a shard with a mask. `SHARD_COUNT` is a power of
/// two, so `hash & (SHARD_COUNT - 1)` is exactly `hash % SHARD_COUNT`
/// – the functional claim, not merely `r < 16`.
fn shard_index_mask(hash: u64) -> (r: u64)
    ensures r == hash % SHARD_COUNT,
{
    let r = hash & (SHARD_COUNT - 1);
    // `by (bit_vector)` hands this one assertion to a bit-blasting
    // solver, which understands `&`, shifts and comparisons over
    // fixed-width integers. It does *not* know the exec semantics of
    // `r`, so `requires` restates the single fact it cannot see: the
    // value of `r`. (The literals are SHARD_COUNT and SHARD_COUNT-1.)
    assert(r == hash % 16) by (bit_vector)
        requires r == hash & 15;
    r
}

// ---------------------------------------------------------------------
// 3. Loops: counting hashes per shard
// ---------------------------------------------------------------------

/// The recursive spec of `count_in_shard`: how many prefixes of
/// `hashes` land in `shard`. Recursion on `drop_last` matches the
/// loop's left-to-right processing (`take(i)`).
spec fn count_in_shard_spec(hashes: Seq<u64>, shard: u64) -> nat
    decreases hashes.len(),
{
    if hashes.len() == 0 {
        0nat
    } else {
        count_in_shard_spec(hashes.drop_last(), shard)
            + if hashes.last() % SHARD_COUNT == shard { 1nat } else { 0nat }
    }
}

/// The step lemma the loop invariant needs: appending one element
/// appends its contribution. The body is two `assert`s – Verus's
/// SMT solver can unfold the recursive spec once it knows
/// `push(x).drop_last() == hashes` and `push(x).last() == x`.
proof fn lemma_count_push(hashes: Seq<u64>, x: u64, shard: u64)
    ensures
        count_in_shard_spec(hashes.push(x), shard)
            == count_in_shard_spec(hashes, shard)
                + (if x % SHARD_COUNT == shard { 1nat } else { 0nat }),
{
    assert(hashes.push(x).drop_last() == hashes);
    assert(hashes.push(x).last() == x);
}

/// Lab 10's per-shard count, now with a loop. Three obligations:
///
/// * the invariant describes the partial result after `i` elements,
/// * `count <= i` rules out overflow of `count + 1`
///   (`i < len <= usize::MAX == u64::MAX` on 64-bit), and
/// * the spec's recursion matches one loop iteration (the lemma).
fn count_in_shard(hashes: &[u64], shard: u64) -> (count: u64)
    requires shard < SHARD_COUNT,
    ensures count == count_in_shard_spec(hashes@, shard),
{
    let mut count: u64 = 0;
    let mut i: usize = 0;
    while i < hashes.len()
        invariant
            i <= hashes.len(),
            count == count_in_shard_spec(hashes@.take(i as int), shard),
            count <= i as u64,
        decreases hashes.len() - i,
    {
        proof {
            // take(i+1) is take(i) plus the element being visited;
            // then the lemma unfolds the spec by one step.
            assert(hashes@.take(i as int + 1)
                == hashes@.take(i as int).push(hashes@[i as int]));
            lemma_count_push(hashes@.take(i as int), hashes@[i as int], shard);
        }
        if hashes[i] % SHARD_COUNT == shard {
            count = count + 1;
        }
        i = i + 1;
    }
    assert(hashes@.take(hashes@.len() as int) == hashes@);
    count
}

} // verus!
