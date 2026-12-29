//! The extra vocabulary for C shims must never weaken ordinary exports or runtime declarations.
use mir2llvm_tv::llvm;

fn parse(body: &str) -> llvm::Result<llvm::Module> {
    let target = mir2llvm::Target::LinuxX64;
    llvm::parse(&format!(
        "target datalayout = {:?}\ntarget triple = {:?}\nattributes #0 = {{ nounwind }}\n{body}",
        target.data_layout(),
        target.triple()
    ))
}

#[test]
fn unknown_attributes_and_unbound_declarations_are_named() {
    for (line, why) in [
        ("define i32 @f(ptr byref([8 x i8]) %a) #0 {", "byref"),
        (
            "declare void @outside(ptr unexpected) nounwind",
            "unexpected",
        ),
        (
            "declare void @mir2llvm_wake(ptr, i8) nounwind",
            "mir2llvm_wake",
        ),
        ("declare void @outside(ptr) nounwind", "outside"),
    ] {
        let error = parse(line).unwrap_err();
        assert!(error.contains(why), "{error}");
    }
}

#[test]
fn no_import_attributes_on_fast_calls_or_runtime_calls() {
    for bad in [
        "call fastcc void @f(ptr byval([8 x i8]) align 8 %a)",
        "call void @mir2llvm_deallocate(ptr sret([8 x i8]) %a, i64 8, i64 8)",
        "call void @llvm.assume(i1 zeroext true)",
    ] {
        let text = format!("define void @f(ptr %a) #0 {{\nentry:\n  {bad}\n  ret void\n}}");
        let error = parse(&text).unwrap_err();
        assert!(error.contains("attribute"), "{error}");
    }
}
