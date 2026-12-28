//! That modules for wasm32 are read with addresses of 32 bits: small functions without a strict operator are validated, a mistake in
//! each is seen, and what only a proof for 64 bits says is refused by name.

use mir2llvm::{Options, Request, Target};
use mir2llvm_tv::subject;
use mir2llvm_tv::verdict::{Kind, Verdict, settle};
use rattle_ir::parse::parse;

fn translate(mir: &str) -> String {
    let request = Request {
        exports: &["t::f".to_string()],
        ..Request::default()
    };
    // It takes no facts, as Rattle proves them for 64 bits alone.
    let options = Options {
        target: Target::Wasm32,
        ..Options::default()
    };
    mir2llvm::translate(&parse(mir).expect("it is MIR"), &request, &options)
        .expect("it has a translation")
        .text
}

fn verdicts(mir: &str, module: &str) -> Vec<Verdict> {
    let program = parse(mir).expect("it is MIR");
    let reports = subject::walk(&program, module, &["t::f".to_string()]);
    let reports = reports.unwrap_or_else(|why| panic!("{why}\n{module}"));
    let (mut all, _) = settle(&[reports], 20).expect("the solvers answer");
    all.remove(0)
}

#[track_caller]
fn validates(mir: &str) -> String {
    let module = translate(mir);
    assert!(module.contains("wasm32-unknown-unknown"), "{module}");
    let all = verdicts(mir, &module);
    assert!(all.iter().any(|it| it.path == "t::f"), "{all:?}");
    for it in all {
        assert_eq!(it.kind, Kind::Validated, "{it:?}\n{module}");
    }
    module
}

/// Checks that the module is fine, and that something in it fails once this text is another.
#[track_caller]
fn catches(mir: &str, from: &str, to: &str, goal: &str) {
    let module = validates(mir);
    assert_eq!(module.matches(from).count(), 1, "{from}\n{module}");
    let wrong = module.replace(from, to);
    let all = verdicts(mir, &wrong);
    let mut found = all.iter().filter(|it| it.kind == Kind::Failed);
    assert!(
        found.any(|it| it.findings.iter().any(|it| it.why.contains(goal))),
        "{all:?}\n{wrong}"
    );
}

#[track_caller]
fn refuses(mir: &str, module: &str, goal: &str) {
    let all = verdicts(mir, module);
    let mut found = all.iter().filter(|it| it.kind == Kind::Refused);
    assert!(
        found.any(|it| it.findings.iter().any(|it| it.why.contains(goal))),
        "{all:?}\n{module}"
    );
}

#[test]
fn an_element_of_a_slice() {
    catches(
        "fn t::f(_0: non_null, _1: usize) -> u64 { term t0 = [u64; 4] let _2: u64 _2 = load *(_0: t0)[_1] return _2 }",
        "getelementptr [8 x i8], ptr %a0, i32 %a1",
        "getelementptr [4 x i8], ptr %a0, i32 %a1",
        "where MIR touches nothing",
    );
}

/// `mir2llvm` writes a known offset with 64 bits here too.
#[test]
fn a_field_after_a_pointer() {
    let mir = "fn t::f(_0: non_null) -> usize {
           term t0 = t::Own let _1: usize let _2: usize
           _1 = load *(_0: t0).0.1
           _2 = load *(_0: t0).0.2
           _1 = sub.wrapping usize _1, _2
           return _1
         }
         type t::Own { variant(raw_pointer, usize, usize) }";
    catches(mir, "i64 8", "i64 4", "the result");
    // An index is cut to the 32 bits of an address, or its sign goes on.
    let module = translate(mir);
    for same in ["i64 4294967304", "i32 8"] {
        for it in verdicts(mir, &module.replace("i64 8", same)) {
            assert_eq!(it.kind, Kind::Validated, "{same}: {it:?}");
        }
    }
}

#[test]
fn addresses_that_wrap_around() {
    let mir = "fn t::f(_0: raw_pointer, _1: usize) -> isize {
           let _2: isize let _3: raw_pointer
           _2 = truncating_cast usize -> isize _1
           _3 = intrinsic offset(_0, _2)
           _2 = intrinsic distance(_3, _0)
           _2 = add.wrapping isize _2, 2147483647:isize
           return _2
         }";
    catches(mir, "2147483647", "2147483646", "the result");
}

/// A call passes one of up to 8 bytes in registers here, and the address of a larger one, which a target of 64 bits would pass so too.
#[test]
fn values_of_a_few_words() {
    for fields in [
        "usize, usize",
        "u8, u8, u8, u8, u8",
        "u32, u32, u32",
        "raw_pointer, u8, u8, u8",
        "u64, usize",
    ] {
        validates(&format!(
            "fn t::f(_0: non_null, _1: non_null) -> unit {{
               term t0 = t::Own let _2: t0
               _2 = load *(_0: t0)
               _2 = call t::g(_2)
               store *(_1: t0) = _2
               return 0:unit
             }}
             fn t::g(_0: t0) -> t0 {{ term t0 = t::Own return _0 }}
             type t::Own {{ variant({fields}) }}"
        ));
    }
}

const STATIC: &str = "fn t::f() -> isize {
   term t0 = t::Own let _0: raw_pointer let _1: isize
   _0 = static_pointer t::OWN
   _1 = load *(_0: t0).0.1
   return _1
 }
 static t::OWN: t0 { term t0 = t::Own initial construct t0.0(static t::NUMBER 0, 6:isize, 7:u8) }
 static t::NUMBER: u32 { initial 5:u32 }
 type t::Own { variant(raw_pointer, isize, u8) }";

#[test]
fn a_static_with_an_address() {
    catches(
        STATIC,
        "\\06\\00\\00\\00",
        "\\06\\00\\00\\01",
        "byte 7 of t::OWN",
    );
}

/// MIR has a negative `isize` with 64 bits. `mir2llvm` refuses each for now, so these are the modules for other numbers with that one in
/// its place.
#[test]
fn negative_words() {
    let minus_two = "18446744073709551614:isize";
    let module = translate(STATIC).replace("\\06\\00\\00\\00", "\\FE\\FF\\FF\\FF");
    let mir = STATIC.replace("6:isize", minus_two);
    for it in verdicts(&mir, &module) {
        assert_eq!(it.kind, Kind::Validated, "{it:?}\n{module}");
    }
    let mir = "fn t::f(_0: isize) -> isize {
           let _1: isize
           switch _0 { 6 => { _1 = 5:isize } 3 => { _1 = 2:isize } otherwise => { _1 = _0 } }
           return _1
         }";
    let module = validates(mir);
    let (from, to) = ("i32 6, label", "i32 4294967294, label");
    assert_eq!(module.matches(from).count(), 1, "{module}");
    let (mir, module) = (
        mir.replace("6 =>", "18446744073709551614 =>"),
        module.replace(from, to),
    );
    for it in verdicts(&mir, &module) {
        assert_eq!(it.kind, Kind::Validated, "{it:?}\n{module}");
    }
    let all = verdicts(&mir, &module.replace(to, "i32 4294967293, label"));
    assert!(all.iter().any(|it| it.kind == Kind::Failed), "{all:?}");
    // Its low 32 bits are those of 6, and it isn't 6.
    refuses(
        &mir.replace("18446744073709551614", "4294967302"),
        &module,
        "isn't a isize here",
    );
}

/// Rattle counted it by layouts for 64 bits.
#[test]
fn an_address_further_into_a_static() {
    let mir = STATIC.replace("t::NUMBER 0", "t::NUMBER 2");
    let module = translate(STATIC);
    refuses(
        &mir,
        &module,
        "an address 2 bytes into the static t::NUMBER",
    );
}

const DISPATCH: &str = "fn t::f(_0: bool) -> usize {
   term t0 = impl \"t::One\" term t1 = impl \"t::Two\"
   let _1: non_null let _2: usize let _3: usize
   cond _0 { _1 = table_pointer t0 } else { _1 = table_pointer t1 }
   _2 = size_from table(_1).0
   _3 = align_from table(_1).0
   _2 = add.wrapping usize _2, _3
   return _2
 }
 impl \"t::One\" { trait t::Trait term t0 = usize part t0 }
 impl \"t::Two\" { trait t::Trait term t0 = u64 part t0 }";

#[test]
fn the_size_in_a_table() {
    let module = validates(DISPATCH);
    assert!(module.contains("{ i32, i32, i32 }"), "{module}");
    let (from, to) = ("i32 4, i32 4 }", "i32 8, i32 4 }");
    catches(DISPATCH, from, to, "isn't what its type needs");
}

#[test]
fn bulk_operations() {
    for (operation, from, to, goal) in [
        (
            "copy_bytes(_0, _1, _2)",
            "llvm.memmove.",
            "llvm.memcpy.",
            "MIR does a bulk operation next",
        ),
        (
            "copy_nonoverlapping(_0, _1, _2)",
            "i32 %a2, i1",
            "i32 1, i1",
            "an operand of",
        ),
        ("fill_bytes(_0, 7:u8, _2)", "i8 7", "i8 6", "an operand of"),
    ] {
        catches(
            &format!(
                "fn t::f(_0: raw_pointer, _1: raw_pointer, _2: usize) -> unit {{ let _3: unit _3 = bulk {operation} return _3 }}"
            ),
            from,
            to,
            goal,
        );
    }
    let mir = "fn t::f(_0: raw_pointer, _1: raw_pointer, _2: usize) -> i8 {
           let _3: i8 _3 = bulk compare_bytes(_0, _1, _2) return _3
         }";
    catches(
        mir,
        "call i32 @mir2llvm_compare_bytes(",
        "call i32 @memcmp(",
        "has bytes to compare",
    );
}

#[test]
fn an_array_that_a_loop_fills() {
    let mir = "fn t::f(_0: non_null, _1: usize) -> unit {
           term t0 = [usize; 100] let _2: t0
           _2 = intrinsic repeat<t0>(_1)
           store *(_0: t0) = _2
           return 0:unit
         }";
    let module = validates(mir);
    assert!(module.contains("phi i64"), "{module}");
    catches(mir, ", 400\n", ", 396\n", "LLVM never wrote byte 396");
}

/// WebAssembly has one thread here, so what is a thread's own is a plain global.
#[test]
fn a_thread_local() {
    catches(
        "fn t::f() -> raw_pointer { let _0: raw_pointer _0 = thread_local_pointer t::OWN return _0 }
         thread_local t::OWN: usize { }",
        "internal global",
        "internal thread_local global",
        "another thread local",
    );
}

/// The proof is for 64 bits, so without the test in LLVM these would be wrong. Neither the operator nor its trap has a rule yet.
#[test]
fn what_is_proved_for_64_bits() {
    for (statement, name) in [
        ("_0 = add.strict usize _0, _0", "`Add(Strict)`"),
        ("_1 = neg isize _1", "`Neg`"),
        ("_1 = abs.strict isize _1", "`Abs(Strict)`"),
        ("_0 = div.strict usize _0, _0", "`Div(Strict)`"),
        ("_0 = rem.strict usize _0, _0", "`Rem(Strict)`"),
        ("_0 = shl.strict usize _0, _0", "`Shl(Strict)`"),
        ("_0 = cast u64 -> usize _2", "the cast `Exact`"),
        ("_0 = cast f64 -> usize _3", "the cast `Exact`"),
        // It holds whatever the operand is, and LLVM tests it all the same.
        ("_0 = div.strict usize _0, 3:usize", "`llvm.trap`"),
    ] {
        let mir = format!(
            "fn t::f(_0: usize, _1: isize, _2: u64, _3: f64) -> usize {{ {statement} _0 = truncating_cast isize -> usize _1 return _0 }}"
        );
        refuses(&mir, &translate(&mir), name);
    }
    // Where a test is gone, that isn't validated either.
    let mir = "fn t::f(_0: usize) -> usize { _0 = add.strict usize _0, _0 return _0 }";
    let wrapping = translate(&mir.replace("strict", "wrapping"));
    refuses(mir, &wrapping, "`Add(Strict)`");
}

/// A constant that 32 bits don't hold is refused and never cut, also beside the module of the one that is left.
#[test]
fn constants_of_64_bits() {
    let mir =
        |bits: &str| format!("fn t::f() -> usize {{ let _0: usize _0 = {bits}:usize return _0 }}");
    let module = translate(&mir("5"));
    refuses(&mir("4294967301"), &module, "isn't a usize here");
}

/// The reader takes just what `mir2llvm` writes for this target.
#[test]
fn a_module_of_another_width() {
    let mir = "fn t::f() -> u32 { abort oops }";
    let program = parse(mir).expect("it is MIR");
    let module = translate(mir);
    for (from, to) in [
        ("p:32:32", "p:64:64"),
        ("wasm32-unknown-unknown", "wasm64-unknown-unknown"),
        ("wasm32-unknown-unknown", "x86_64-unknown-linux-gnu"),
        ("@mir2llvm_allocate(i32,", "@mir2llvm_allocate(i64,"),
        (
            "declare i32 @memcmp",
            "declare void @mir2llvm_wake(ptr, i32) nounwind\ndeclare i32 @memcmp",
        ),
    ] {
        assert_eq!(module.matches(from).count(), 1, "{from}\n{module}");
        let odd = module.replace(from, to);
        let why = subject::walk(&program, &odd, &["t::f".to_string()]).expect_err(to);
        assert!(why.contains("no rule for the line"), "{why}");
    }
}

/// Rattle takes `usize` for `u64`, so its proof lets a call have one for the other.
#[test]
fn calls_with_types_of_another_width() {
    let callee = "fn t::g(_0: u64) -> u64 { return _0 }";
    let mir = |own: &str| {
        format!("fn t::f(_0: {own}) -> u64 {{ let _1: u64 _1 = call t::g(_0) return _1 }} {callee}")
    };
    validates(&mir("u64"));
    let odd = mir("usize");
    refuses(&odd, &translate(&odd), "a call of t::g has other types");
    let mir = "fn t::f(_0: raw_pointer, _1: u64) -> u64 { let _2: u64 _2 = call indirect _0(_1) return _2 }";
    refuses(mir, &translate(mir), "a call by a pointer");
}

const METHOD: &str = "fn t::f(_0: bool, _1: u64) -> u64 {
   term t0 = impl \"t::One\" term t1 = impl \"t::Two\"
   let _2: non_null let _3: u64
   cond _0 { _2 = table_pointer t0 } else { _2 = table_pointer t1 }
   _3 = call method table(_2).t::Trait.0(_1)
   return _3
 }
 fn t::one(_0: u64) -> u64 { return _0 }
 fn t::two(_0: u64) -> u64 { _0 = add.wrapping u64 _0, 1:u64 return _0 }
 impl \"t::One\" { trait t::Trait term t0 = usize part t0 method t::one }
 impl \"t::Two\" { trait t::Trait term t0 = u64 part t0 method t::two }";

#[test]
fn a_method_with_types_of_another_width() {
    let module = validates(METHOD);
    let odd = METHOD.replace("fn t::two(_0: u64)", "fn t::two(_0: usize)");
    let odd = odd.replace("_0 = add.wrapping u64 _0, 1:u64 return _0", "return 1:u64");
    refuses(&odd, &translate(&odd), "a call of t::two has other types");
    // Without its case, the same is no less than with 64 bits.
    let case = module
        .lines()
        .find(|it| it.trim_start().starts_with("switch "))
        .expect("a switch");
    let last = case.rfind(" i32 ").expect("a case");
    let less = format!("{} ]", &case[..last]);
    let all = verdicts(&odd, &module.replace(case, &less));
    assert!(
        all.iter().any(|it| it
            .findings
            .iter()
            .any(|it| it.why.contains("has no case for the table"))),
        "{all:?}\n{less}"
    );
}

/// The proof that nothing gets there is for 64 bits alone.
#[test]
fn what_is_never_reached_with_64_bits() {
    catches(
        "fn t::f(_0: bool) -> u32 { cond _0 { return 1:u32 } else { unreachable } }",
        "call void @llvm.trap()",
        "ret i32 2",
        "MIR does `unreachable` next",
    );
    catches(
        "fn t::f(_0: u64) -> usize { let _1: usize _1 = intrinsic transmute<u64, usize>(_0) return _1 }",
        "call void @mir2llvm_abort()",
        "ret i32 2",
        "MIR does a `transmute` between two sizes next",
    );
}
