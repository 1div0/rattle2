use super::*;
use crate::ir::{Access, Api, AsyncFunction, Closure, Function, Type};

#[test]
fn nodiscard_with_msvc_language_version() {
    let api = Api::default();
    let text = header(&Abi::new(&api, "test").unwrap()).text;
    let (guard, _) = text
        .split_once("\n#define TEST_MUST_USE [[nodiscard]]")
        .unwrap();
    let guard = guard.lines().last().unwrap();
    assert!(
        guard.contains("|| (defined(_MSVC_LANG) && _MSVC_LANG >= 201703L)"),
        "{guard}"
    );
}

#[test]
fn async_contract_has_a_task_and_callback_once() {
    let function = Function {
        path: vec!["test".into(), "run".into()],
        docs: String::new(),
        receiver: None,
        params: Vec::new(),
        ok: Type::Unit,
        err: None,
        holds: false,
        rebuilds: false,
        total: true,
        no_foreign_callback: true,
        no_block: true,
        loans: vec![None],
        access: Access::Call,
    };
    let api = Api {
        async_functions: vec![AsyncFunction {
            function,
            callback: Closure {
                is_mut: false,
                params: vec![Type::Bool, Type::Bool, Type::Bool],
                ok: Type::Unit,
                err: None,
            },
        }],
        crates: vec!["test".into()],
        ..Api::default()
    };
    let text = header(&Abi::new(&api, "test").unwrap()).text;
    assert!(text.contains("typedef struct test_task test_task;"));
    assert!(text.contains("typedef void (*test_run_async_callback)(void *user_data, bool cancelled, bool error, bool value);"));
    assert!(
        text.contains(
            "test_task *test_run_async(test_run_async_callback callback, void *user_data);"
        )
    );
}
