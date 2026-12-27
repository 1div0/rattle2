# Foreign calls

<!-- proven: native_moq -->
| Claim | How we know |
|---|---|
| [`native_ffi`](#foreign-calls), a program that calls `rustls`, `rind` and UDP in C, never panics, overflows or goes out of bounds | **Proven** by Rattle, about its MIR, if [48 axioms](native_ffi.verdict.axioms) about that foreign code hold |
| [`native_moq`](../native_moq/README.md#moq-over-native-quic), which `native_ffi` uses, runs MoQ sessions over native QUIC connections, and never panics or overflows whatever comes | **Proven** by Rattle, about its MIR, if [the same axioms](native_ffi.verdict.axioms) hold |
| Those axioms hold | **Tested**, [in detail](#foreign-calls) |
| moq's own client publishes and subscribes through `native_moq`, and is refused by name if its version is another | **Tested** over loopback, [in detail](../native_moq/README.md#moqs-own-client) |
<!-- /proven -->

**This is for programs that Rattle's own compiler makes.** [A library that C calls](../c_abi/README.md#a-library-that-c-calls) gets C another way, which needs no axiom in the proof.

A native relay needs a TLS stack, an AEAD, and many datagrams in one system call, and Rattle's library has none of them. [`rattle/native_ffi`](src/main.rt) is a spike that borrows all three. It does a TLS handshake with `rustls` and `rind`, seals QUIC packets with the keys, sends them over loopback in runs that the kernel cuts up (GSO) and joins again (GRO), and opens them. It ships nothing, and `just native-ffi` runs it.

[`native_crypto`](../native_crypto) calls [Rust](../../native/src/tls.rs), behind the `PacketKey` and `HeaderKey` of [`kuic_packet`](../kuic_wire/README.md#quic-wire). [`native_udp`](../native_udp) calls [196 lines of C](../../native/src/udp.c) around `sendmmsg` and `recvmmsg`, which keep no state.

[`native_kuic_provider`](../native_kuic_provider) adds QUIC v1 Initial keys, Retry integrity, address tokens, reset signatures and key updates to that program. An endpoint owns one `Keeper` and lends it for each operation. Give each connection its own `Session`. A TLS write transfers the new keys once, after the bytes to send under the previous keys. Drop keys when retiring their level. A phase change replaces only packet keys. Calling `end` consumes the owner, so there is no stale ID to call through. Keep the replay cache alive for as long as its token secret, or rotate the secret when restarting. A full cache refuses new validations until an entry expires.

The [native driver](src/bridge.rt) passes datagrams in memory between two endpoints on a single path. It runs the same [router](../kuic_endpoint/src/endpoint.rt) and [connection](../kuic_connection/src/edge.rt) as the translated programs. The router borrows the endpoint's keeper. A [connection](../native_kuic_provider/src/connection.rt) owns its TLS session and draws its own randomness. It takes sealed validation tokens for the peer's IP at setup, so no reference to the keeper outlives a call. **Those tokens are for that IP and that time:** their lifetime counts from the start of the connection and not from when NEW_TOKEN is sent, and a peer that moved to another IP gets none, so its next connection there may need a Retry. Retransmissions can use the same sealed bytes. A random draw fails only if the system gives no random bytes, and then stops the connection, while a normal close can still send its final packet and drain.

[`native_moq`](../native_moq/README.md#moq-over-native-quic) puts MoQ sessions on such connections. The program [runs both ends of it](src/moq.rt) in memory, and `native_ffi serve PROTOCOLS COUNT` [serves it over UDP](src/serve.rt), until COUNT connections are over. `just native-moq` has moq's own client talk to that. The native relay still uses TCP.

The [translated tests](../../generated/kuic_tls.rs) call the same [Rust implementation](../../native/src/provider.rs) through the test table. Only the interpreter and table implementations supply deterministic equations for opening packets and checking Retry. The shared contracts describe the answer of each call. A native opening must fit the payload, and the Retry checks on IDs, ordering and token length still apply regardless of the foreign verdict. No foreign axiom says which packet authenticates.

| | |
|---|---|
| The program's MIR, headers and entries included, never panics, overflows or goes out of bounds | **Proven, if [48 axioms](native_ffi.verdict.axioms) hold.** One that is false voids all of it |
| Those 48 foreign functions and drops stay within what they are given, give valid values, and return. Five clauses bound an entry count (twice), a plaintext length, a datagram range and a random draw | **Tested.** [These tests](../../native/tests/contracts) call them, with bad lengths where they take a slice, at the edge of a page that nobody may touch, on several threads, and for UDP with full buffers. The list says why each holds |
| The [RFC 9001 vectors and token checks](../../native/tests/contracts/provider.rs), randomness bounds and replay rejection | **Tested.** No proof of entropy, cryptography or the foreign implementation |
| Retry, handshake confirmation, protected datagrams in both directions, a key update, rejection of damaged packets and token replay, retransmission after losing NEW_TOKEN, and delivery of the close code and reason | **Tested** in the linked native image |
| MoQ over it, by ALPN, by a SETUP and without ALPN, with refused versions, damaged packets and teardown, between two of ours and [with moq's own client](../native_moq/README.md#moqs-own-client) | **Tested** in the linked native image |
| The handshake, that packets open and that tampered ones don't, GSO, GRO, and ECN on IPv4 and IPv6 | **Tested** over loopback |
| The executable: Rattle's compiler, the link, libc, and the foreign code | Trusted. With an axiom, a verdict is only about the MIR |
| No packet number is used twice with one key, which would [give away what it sealed](../kuic_seal/README.md#the-key-that-seals) | **Proven,** if the same axioms hold, and `rustls` makes a nonce of the numbers as QUIC says. The benchmark, which sends nothing and isn't proven, does use them again |

**A false contract is proven all the same,** such as one by which `send` always sends everything. Only the tests can refute it. `just ci` proves the program too, and fails if the list isn't the verdict's own.

**Measurements of the original spike, before the provider.** Rattle's part of the executable has 0.2 MB, and the foreign image 5.3 MB. That is 20 crates that others wrote, with 930,000 lines, of which `rind` has 670,000 and 3.8 MB. The C has 2 KB.

**What a call costs.** Rattle's compiler at `-O3`, on a Ryzen 9 9950X, with instructions from Valgrind. This is an unproved build, since a benchmark has to call into it, and no verdict allows that.

| Native Rattle | Time | Instructions |
|---|---:|---:|
| Calls C, or Rust | 1.9 ns | 33 |
| Calls Rattle | 0.8 ns | 8 |
| Is called by Rust, and changes stacks | 5.6 ns | 150 |
| Protects a packet of 1200 bytes, in 2 calls | 102 ns | 3,546 |
| Opens it, in 2 calls | 91 ns | 3,620 |
| Protects it with `kuic_packet`'s header and a copy | 111 ns | 3,897 |
| Opens that | 101 ns | 3,921 |

| Rust alone (`rustc`) | Time | Instructions |
|---|---:|---:|
| Calls C | 1.0 ns | 9 |
| Protects the packet with the same `rind` | 99 ns | 3,468 |
| Opens it | 85 ns | 3,533 |

These are ns for each datagram of 1200 bytes over loopback, whose receiver's side of the kernel is in the time to send. A run is one entry with GSO, and 64 datagrams take two:

| Native Rattle | 1 | 8 | 64 | Run of 8 | Runs for 64 |
|---|---:|---:|---:|---:|---:|
| Send | 634 | 568 | 556 | 90 | 34 |
| Receive | 216 | 116 | 92 | 34 | 17 |

| Rust alone (`rustc`) | 1 | 8 | 64 | Run of 8 | Runs for 64 |
|---|---:|---:|---:|---:|---:|
| Send with the same C | 599 | 541 | 528 | 86 | 34 |
| Send with `quinn-udp` | 594 | 603 | 604 | 89 | 36 |
| Send with `std` | 553 | 566 | 565 | | |
| Send with our C over `io_uring` | 664 | 674 | 661 | 98 | 39 |
| Receive with the same C | 217 | 116 | 97 | 33 | 17 |
| Receive with `quinn-udp` | 300 | 137 | 114 | 44 | 19 |
| Receive with `std` | 176 | 120 | 108 | | |
| Receive with our C over `io_uring` | 303 | 238 | 219 | 45 | 21 |

Each time is the fastest of four runs, since other work on the machine only adds to it. A second run came within 7% of each, but the slowest took up to 80% longer. Sending 64 from Rattle takes 5% longer than from Rust, which isn't the call: that is only 188 instructions more for all 64. We don't know what it is.

- **The boundary is cheap enough for each packet.** It adds 3 to 6 ns to one, or 3% to 7% of its cryptography. For UDP it is shared by the whole batch. A handler that Rust calls for each packet would pay 6 ns more, so let Rattle own the loop.
- **GSO is what counts,** and not the number of calls: a run of datagrams is 16 times as cheap to send as each by itself, while `sendmmsg` alone saves 7%.
- **These calls stay foreign:** the TLS handshake, sealing and opening, the masks of packet numbers, and sending and receiving in batches with their control data. Headers, packet numbers, buffers and the event loop don't have to be. [Our audit of cryptography in Rattle](../corpus/README.md#cryptography-in-rattle) says what would change that.
- **No `io_uring` behind these functions.** A `&mut [u8]` ends when the call returns, so [the ring](../../native/bench/ring.c) has to wait for the kernel, and then it is slower each time. It could only gain by keeping buffers between calls. That takes ones that the foreign side owns, with contracts about its state that are harder to believe.

**Limits.** It has no session tickets, and an IPv6 address has no scope. The [UDP server](src/serve.rt) sends one datagram for each entry, without GSO, and is one thread that waits up to a timeout of its connections. Its server's certificate is made as it starts. We measured no real network card.
