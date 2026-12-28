# kodecs' H.265 parser

<!-- proven -->
| Claim | How we know |
|---|---|
| [kodecs' H.265 parser](#kodecs-h265-parser), `kodecs_h265`, never panics, overflows or reads out of bounds, whatever the bytes, and always ends | **Proven** by Rattle, about its MIR |
| It reads the same as kodecs' own | **Tested**, [in detail](#kodecs-h265-parser) |
<!-- /proven -->

The H.265 parser of [kodecs](https://github.com/moq-dev/kodecs) at [`d640172`](https://github.com/moq-dev/kodecs/tree/d640172b92d25071eb54654c1d228330b40d1583) that reads what a stranger sends: [`kodecs_h265`](src), for NAL units, parameter sets and slice headers. The RTMP wire layer that was ported beside it is now [kodecs' own](https://github.com/moq-dev/kodecs/tree/main/kodecs-rtmp), in Rattle.

| Claim | How we know |
|---|---|
| Every function ends, and none panics, overflows, or reads out of bounds, whatever the bytes | **Proven** by Rattle, for `usize` of 32 and 64 bits. The standard library below it is only proven for x86-64 Linux |
| It reads the same as kodecs' own, errors included | **Tested** by [`just parity kodecs_h265`](../../parity/kodecs/src): once a million streams, and 100,000 in every run, both mutated from kodecs' own fixtures and made up |
| The distances between pictures fit in 32 bits | **Tested.** If not, it is an error and no panic |

**The Rust is tested** on its [recorded inputs](mir/cases.txt), with kodecs' fixtures among them: it, Rattle's interpreter and kodecs' own crate give the same answers in debug, release and AddressSanitizer ([only built](../../docs/testing.md#which-tests-run-on-32-bits) for wasm32 and armv7). Miri takes [some](../../docs/testing.md#which-cases-miri-runs).

A few things differ from kodecs:

- An H.264 or H.265 payload of over 256 MiB is refused, so that a bit's position fits in 32 bits. Only an H.265 slice may be longer.
- An H.265 slice has its first 256 bytes unescaped, and twice as many each time that its header goes on. So a header's length, and not its slice's, bounds what is allocated. Finding slice data after the header reads on in place, up to the first byte that isn't zero.
- An SPS that comes again always has its PPSs read again, where kodecs compares it first. The result is the same.
- In Rust, the H.265 structs are plain and have kodecs' own fields, but a `Pps` comes without its SPS, which kodecs shares by `Arc`. `Parser::vps`, `sps` and `pps` give copies. `Sps::visible_rectangle` and `max_dpb_size` take the SPS by value, as `mir2rs` doesn't lend MIR a struct with a `Vec` of structs.
