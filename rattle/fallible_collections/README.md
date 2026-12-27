# Collections that can run out of memory

<!-- proven -->
| Claim | How we know |
|---|---|
| [`fallible_collections`](#collections-that-can-run-out-of-memory), a deque and a seeded hash map, hold what their operations say, and never abort for a lack of memory | **Proven** by Rattle, about its MIR, [in detail](#collections-that-can-run-out-of-memory) |
| `fallible_collections` answers as Rust's `VecDeque` and `HashMap` do, and gives an error for each allocation that is refused | **Tested**, [in detail](#collections-that-can-run-out-of-memory) |
<!-- /proven -->

Rattle's `VecDeque` and `HashMap` abort when there is no memory for a new element. [`rattle/fallible_collections`](.) has two that give the element back instead, on the pinned Rattle as it is. [`FallibleDeque<T>`](src/deque.rt) is a ring, and [`FallibleMap<K, V>`](src/map.rt) a hash table with a seed from its host. Both are over `std::slot::Slots`.

```rattle
let mut waiting: FallibleDeque<Packet> = FallibleDeque::new();
if let Err(packet) = waiting.try_push_back(packet) { shed(packet); }
let mut peers: FallibleMap<u64, Peer> = FallibleMap::new(SeededState { key0, key1 });
let Ok(had) = peers.try_insert(id, peer) else { return refuse() };
```

| Claim | How we know |
|---|---|
| **No operation aborts for a lack of memory.** A failed `try_reserve`, `try_push_back`, `try_push_front` or `try_insert` changes nothing, and the last three give back what they got | **Proven**, by [the list of what the crate may do](specs/Allows.antt) and each `ensures`. A drop of a `T`, `K` or `V`, or a method of a `K` that isn't ours, may do whatever its own crate says |
| The deque holds the list that its operations say, from either end | **Proven** ([`Rings.antt`](specs/Rings.antt)) |
| **The map has each key once,** `get`, `get_mut` and `remove` find a key exactly if it is there, and no operation changes what another key has | **Proven** ([`Maps.antt`](specs/Maps.antt)). Its order isn't specified |
| Dropping either one empties it first, so nothing in a slot leaks | **Proven** |
| After `try_reserve(n)`, `n` more need no memory | **Tested** only, [with an allocator that refuses all](../../generated/fallible_collections/tests/refuse.rs). No contract says it, so a proof still has to handle each error |
| No panic, no overflow and no index out of bounds, each function ends, and none makes a system call but for memory | **Proven**, for a 32-bit and a 64-bit `usize`, though `core`'s own proof is only about 64 bits |
| A tag is the SipHash-2-4 of a key's bytes under the seed | **Proven**, by [`kuic_tokens`](../kuic_tokens/src/siphash.rt). That a peer who doesn't know the seed can't pick keys that collide is **trusted** to SipHash, and that the seed is random and secret is up to the host |
| The translation does what Rattle's interpreter does | **Tested** on [its inputs](mir/cases.txt) in debug, release and AddressSanitizer, on [some of them](../../docs/testing.md#which-cases-miri-runs) in Miri, and by hand on wasm32 and armv7, for which `just ci` [only builds it](../../docs/testing.md#which-tests-run-on-32-bits) |
| They answer as Rust's `VecDeque` and `HashMap` do | **Tested** on the same inputs, and on [100,000 random scripts](../../generated/fallible_collections/tests/cases.rs) for the deque and for each of two types of key, 1,000 of them in debug and 20 in Miri |
| In the generated Rust a refused allocation is an error too, and nothing leaks | **Tested**, by [an allocator that refuses each allocation of a script in turn](../../generated/fallible_collections/tests/refuse.rs), alone or with all after it, and counts the blocks that are left. AddressSanitizer and Miri run it too |

- **A key is its bytes.** [`MapKey`](src/key.rt) gives them for `u32`, `u64`, `u128`, `[u8; N]`, `Vec<u8>` and `&[u8]`, so a borrowed key finds an owned one. Two types with the same bytes are the same key, so don't mix them in one map.
- **Churn takes no memory.** A removal moves later entries back instead of leaving a mark, so only growth allocates. A quarter of the table stays free. A key that is new is probed for twice.
- **Growth copies.** `Slots::try_grow` may abort by its own contract, so both take a new block and move all to it, and have two blocks for that long.
- **Not here:** iteration, `retain`, shrinking and an entry API, nor the deque's `back`, `front_mut`, `back_mut`, `insert`, `remove` and access by index, which some users of `VecDeque` need first. Neither has a `destroy_empty`, so it has to hold values that are `Drop` to go away. Nothing bounds how much a peer makes you hold, so [the caller has to](../GUIDE.md#memory). How long a probe gets isn't proven, and we haven't measured either against Rust's.
- `mir2rs` exports no type parameters, so Rust gets [`ByteDeque` and `ByteMap`](src/exported.rt), of byte strings.
