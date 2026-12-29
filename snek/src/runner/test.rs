//! A planner that lies to the compiled runner, about crates that Rattle proves for real. `rattle/test_runner.sh` runs these, as they need
//! the toolchain and that program.

use super::*;
use crate::Host;
use snek::session::State;
use std::fs;
use std::sync::MutexGuard;
use tempfile::TempDir;

const PROVE: Mode = Mode::Prove { executable: None };
const NEEDS: &str = "the native runner is required";

/// A library that is a program too, and a program that uses it. Rattle needs neither of the spare files, which are of the
/// library as they are no source.
fn write(folder: &Path, inner: &str) {
    let auto = "pub from Rattle.core.specs.Lemmas.Auto use auto as default_tactic\n";
    let files = [
        ("low/src/lib.rt", "pub mod inner;\n"),
        ("low/src/inner.rt", inner),
        ("low/src/main.rt", "fn main() -> u8 { 0 }\n"),
        ("low/src/spare.txt", ""),
        ("low/proofs/Lib.antt", auto),
        ("top/src/main.rt", "fn main() -> u8 { low::inner::two() }\n"),
        ("top/src/spare.txt", ""),
        ("top/proofs/Lib.antt", auto),
    ];
    for (path, text) in files {
        let path = folder.join(path);
        fs::create_dir_all(path.parent().expect("a folder")).expect("a new folder");
        fs::write(path, text).expect("a new file");
    }
}

const TWO: &str = "pub fn two() -> u8 { 2 }\n";

/// One at a time, as a process that another test starts can hold a new copy of the runner open, and then nothing may run it.
static TURN: Mutex<()> = Mutex::new(());

struct World {
    host: Host,
    disk: TempDir,
    _turn: MutexGuard<'static, ()>,
}

impl World {
    fn new(inner: &str) -> Self {
        let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
        let disk = tempfile::tempdir().expect("a folder");
        write(disk.path(), inner);
        let host = Host::open().expect("the toolchain");
        assert!(host.runner.is_some(), "{NEEDS}");
        World { host, disk, _turn }
    }

    /// The first so many crates, as an honest planner reads them.
    fn crates(&self, count: usize) -> Vec<Crate> {
        let reader = crate::repo::Reader::Run(&self.host.store);
        let read = |name: &str| {
            let read = self.host.repo.read(&self.disk.path().join(name), reader);
            read.expect("a crate")
        };
        let mut crates: Vec<_> = ["low", "top"][..count].iter().map(|it| read(it)).collect();
        if let Some(top) = crates.get_mut(1) {
            top.below = vec!["low".to_owned()];
        }
        crates
    }

    fn plan(&self, told: &[Crate], mode: &Mode) -> (Plan, Asks) {
        let (mut plan, mut asks) = (Plan::new(), Asks::default());
        plan.add(told, mode, &self.host.logic, &self.host.tools, None)
            .expect("a plan");
        asks.note(&plan, told, mode, None).expect("its crates");
        (plan, asks)
    }

    /// What the runner says of the last claim, and whether all steps of it passed.
    fn says(&self, plan: &Plan, asks: &Asks, action: Action) -> (Verdict, bool) {
        let toolchain = self.host.toolchain.clone();
        let policy = Policy::Reuse;
        let session = Session::weighted(plan, toolchain, policy, drive::BUDGET, drive::weight);
        let folders = BTreeMap::new();
        let done = self
            .host
            .drive(session, action, asks, &folders, |_| Ok(None));
        let (session, printed, verdicts) = done.expect("an answer");
        // What `cargo test` shows of one that fails.
        for (id, text) in &printed.texts {
            println!("{}: {text}", plan.step(*id).expect("a step").name());
        }
        let last = plan.aims().last().expect("a claim");
        let has_passed =
            |it: &StepId| matches!(session.state(*it), State::Passed(_) | State::Reused(_));
        let has_passed = last.needs.iter().all(has_passed);
        let mut said = verdicts.expect(NEEDS).0;
        (said.pop().expect("a verdict"), has_passed)
    }
}

#[test]
#[ignore = "it needs the toolchain and the runner: rattle/test_runner.sh"]
fn an_honest_plan_is_believed() {
    let world = World::new(TWO);
    let (plan, asks) = world.plan(&world.crates(2), &PROVE);
    // Twice, as the second finds the receipts of the first.
    for _ in 0..2 {
        let (said, has_passed) = world.says(&plan, &asks, Action::Prove);
        assert!(
            has_passed && matches!(said, Verdict::Proven(Some(_))),
            "{said:?}"
        );
    }
    let session = Session::new(&plan, world.host.toolchain.clone(), Policy::OnlyLook, 1);
    let folders = BTreeMap::new();
    let done = world
        .host
        .drive(session, Action::Status, &asks, &folders, |_| Ok(None));
    let (session, _, verdicts) = done.expect("an answer");
    for (at, aim) in plan.aims().iter().enumerate() {
        let standing = snek::ledger::standing(&session, aim, None).expect("a standing");
        assert!(standing.is_good());
        let verdicts = verdicts.as_ref().expect(NEEDS);
        verdicts.agree(&plan, at, &standing).expect("the same");
        // It takes no other word for that of the runner.
        assert!(verdicts.agree(&plan, at, &Standing::Unknown).is_err());
    }
}

type Lie = (&'static str, fn(&World, &mut [Crate]));

#[test]
#[ignore = "it needs the toolchain and the runner: rattle/test_runner.sh"]
fn a_plan_for_other_crates_is_wrong() {
    let lies: [Lie; 5] = [
        ("omits a file of the library", |_, it| {
            it[0].files.remove("src/spare.txt").expect("a file");
        }),
        ("omits a file of the program", |_, it| {
            it[1].files.remove("src/spare.txt").expect("a file");
        }),
        ("says that only the program has a file", |_, it| {
            assert!(it[0].of_program.insert("src/spare.txt".to_owned()));
        }),
        ("swaps a hash of the library", |world, it| {
            let other = world.host.store.add_bytes(b"pub fn two() -> u8 { 3 }\n");
            it[0]
                .files
                .insert("src/inner.rt".to_owned(), other.expect("a file"));
        }),
        ("swaps a hash of the program", |world, it| {
            let other = world.host.store.add_bytes(b"fn main() -> u8 { 1 }\n");
            it[1]
                .files
                .insert("src/main.rt".to_owned(), other.expect("a file"));
        }),
    ];
    let world = World::new(TWO);
    for (what, lie) in lies {
        let mut told = world.crates(2);
        lie(&world, &mut told);
        let (plan, asks) = world.plan(&told, &PROVE);
        let (said, has_passed) = world.says(&plan, &asks, Action::Prove);
        // Rattle proves what the plan is of, so only the runner stands between that and a `proven`.
        assert!(has_passed, "{what}");
        assert_eq!(said, Verdict::Wrong, "{what}");
    }
}

#[test]
#[ignore = "it needs the toolchain and the runner: rattle/test_runner.sh"]
fn an_edit_after_the_plan_is_wrong() {
    let world = World::new(TWO);
    let (plan, asks) = world.plan(&world.crates(2), &PROVE);
    write(world.disk.path(), "pub fn two() -> u8 { 4 }\n");
    let (said, has_passed) = world.says(&plan, &asks, Action::Prove);
    assert!(has_passed);
    assert_eq!(said, Verdict::Wrong);
}

#[test]
#[ignore = "it needs the toolchain and the runner: rattle/test_runner.sh"]
fn a_foreign_declaration_can_not_be_hidden() {
    let inner = "unsafe extern \"C\" { pub safe fn far() -> u8; }\npub fn two() -> u8 { 2 }\n";
    let world = World::new(inner);
    let mut told = world.crates(1);
    told[0].files.remove("src/main.rt");
    fs::remove_file(world.disk.path().join("low/src/main.rt")).expect("a file");
    let (plan, asks) = world.plan(&told, &PROVE);
    let (said, _) = world.says(&plan, &asks, Action::Prove);
    assert_eq!(said, Verdict::Conditional(vec!["low".to_owned()], None));

    assert!(told[0].is_foreign);
    told[0].is_foreign = false;
    let (plan, asks) = world.plan(&told, &PROVE);
    let (said, has_passed) = world.says(&plan, &asks, Action::Prove);
    assert!(has_passed);
    assert_eq!(said, Verdict::Wrong);
}

#[test]
#[ignore = "it needs the toolchain and the runner: rattle/test_runner.sh"]
fn a_script_that_nobody_asked_for_is_refused() {
    let world = World::new(TWO);
    let (plan, _) = world.plan(&world.crates(1), &PROVE);
    let id = plan.aims().last().expect("a claim").needs[0];
    let mut step = plan.step(id).expect("a step").clone();
    step.kind = Kind::Image;
    step.command = vec!["rattle/snek_runner/image.sh".to_owned()];
    let plan = plan.replaced(id, step);
    let mut asks = Asks::default();
    let told = world.crates(1);
    asks.note(&plan, &told, &PROVE, None).expect("its crates");
    let session = Session::new(&plan, world.host.toolchain.clone(), Policy::Reuse, 1);
    let folders = BTreeMap::new();
    let done = world
        .host
        .drive(session, Action::Prove, &asks, &folders, |_| Ok(None));
    // It ends before any step starts, so it says nothing of a claim either.
    assert!(done.is_err());
}

#[test]
#[ignore = "it needs the toolchain and the runner: rattle/test_runner.sh"]
fn a_trial_is_no_proof() {
    let world = World::new(TWO);
    let told = world.crates(2);
    let (plan, asks) = world.plan(&told, &Mode::Trial { only: Vec::new() });
    let (said, has_passed) = world.says(&plan, &asks, Action::Check);
    assert!(has_passed);
    assert_eq!(said, Verdict::Trial);
    let (said, has_passed) = world.says(&plan, &asks, Action::Prove);
    assert!(has_passed);
    assert_eq!(said, Verdict::Wrong);

    // The command of a proof with one more word is a trial, whatever the plan calls it.
    let (plan, asks) = world.plan(&told, &PROVE);
    let mut trials = 0;
    for id in plan.aims().last().expect("a claim").needs.clone() {
        let mut step = plan.step(id).expect("a step").clone();
        if step.kind != Kind::Theorem {
            continue;
        }
        step.command.push("--trial".to_owned());
        let (said, _) = world.says(&plan.replaced(id, step), &asks, Action::Prove);
        assert!(
            matches!(said, Verdict::Wrong | Verdict::Failed(..)),
            "{said:?}"
        );
        trials += 1;
    }
    assert!(trials > 0);
}

#[test]
#[ignore = "it needs the toolchain and the runner: rattle/test_runner.sh"]
fn confirmation_checks_the_saved_states_and_the_pin() {
    let mut world = World::new(TWO);
    let runner = world.host.runner.as_mut().expect(NEEDS);
    let mut toolchain = world.host.toolchain.clone();
    runner.confirm(&toolchain).expect("the pinned compiler");
    toolchain.compiler = Digest::of(b"a different compiler");
    assert!(runner.confirm(&toolchain).is_err());
    // Corrupt the last hint, leaving both the compiler and its expected hash alone.
    *runner.host.0.last_mut().unwrap() ^= 1;
    assert!(runner.confirm(&world.host.toolchain).is_err());
}

#[test]
#[ignore = "compiled graph runner"]
fn graph_runs_and_reuses_the_proof() {
    let world = World::new(TWO);
    let crates = world.crates(2);
    let run = |action, only: Option<&[String]>| {
        let request = graph::request(&world.host, &crates, action, only);
        graph::run(&world.host, &crates, action, request).expect("graph response")
    };
    let mut fresh = graph::request(&world.host, &crates, Action::Prove, None);
    // The policy byte follows the graph and action words.
    fresh.0[4 + "graph".len() + 4 + "prove".len()] = 1;
    let (proof, records) = graph::run(&world.host, &crates, Action::Prove, fresh).unwrap();
    assert!(
        matches!(
            proof.as_slice(),
            [Verdict::Proven(None), Verdict::Proven(Some(_))]
        ),
        "{proof:?}"
    );
    let first = records[1].as_ref().unwrap();
    assert_eq!(first.len(), 9);
    assert!(first.iter().all(|step| step.why == Why::New));
    assert_eq!(first[8].name, "top.mir");
    let (again, reused) = run(Action::Prove, None);
    assert_eq!(again, proof);
    let second = reused[1].as_ref().unwrap();
    assert_eq!(first.len(), second.len());
    for (a, b) in first.iter().zip(second) {
        let mut a = a.clone();
        a.why = Why::Reused;
        assert_eq!(&a, b);
    }
    assert_eq!(run(Action::Status, None).0, proof);
    let (trial, records) = run(Action::Check, Some(&["main".to_owned()]));
    assert_eq!(trial, [Verdict::Trial]);
    let steps = records[0].as_ref().unwrap();
    assert_eq!(steps.len(), 3);
    assert_eq!(steps.last().unwrap().name, "top.trial");
    // With no previous explain record even a trial is new.
    assert_eq!(steps.last().unwrap().why, Why::New);
    // The original path must see the same MIR and keys, including the library/program split.
    let (plan, asks) = world.plan(&crates, &PROVE);
    let session = Session::new(&plan, world.host.toolchain.clone(), Policy::OnlyLook, 1);
    let (_, _, verdicts) = world
        .host
        .drive(session, Action::Status, &asks, &BTreeMap::new(), |_| {
            Ok(None)
        })
        .unwrap();
    assert_eq!(verdicts.unwrap().0, proof);
}

fn refused(world: &World, crates: &[Crate], message: Message) {
    let mut child = world.host.runner.as_ref().unwrap().take().unwrap();
    super::write(child.child.stdin.as_mut().unwrap(), &message).unwrap();
    // Rejection must precede even TOOLCHAIN, the first reply before any cache or step event.
    let mut out = Vec::new();
    child
        .child
        .stdout
        .as_mut()
        .unwrap()
        .read_to_end(&mut out)
        .unwrap();
    assert!(
        out.is_empty(),
        "unexpected reply to {} crates",
        crates.len()
    );
    assert_eq!(child.child.wait().unwrap().code(), Some(2));
    child.group.reaped();
}

#[test]
#[ignore = "compiled graph runner"]
fn graph_rejects_changes_before_scheduling() {
    let world = World::new(TWO);
    let crates = world.crates(2);
    let message = |crates: &[Crate]| graph::request(&world.host, crates, Action::Prove, None);
    for i in 0..2 {
        let mut bad = crates.clone();
        bad[i].files.remove("src/spare.txt").unwrap();
        refused(&world, &bad, message(&bad));
        let mut bad = crates.clone();
        bad[i]
            .files
            .insert("src/spare.txt".into(), Digest::of(b"wrong"));
        refused(&world, &bad, message(&bad));
    }
    let mut bad = crates.clone();
    bad[0].of_program.insert("src/spare.txt".to_owned());
    refused(&world, &bad, message(&bad));
    let trial = graph::request(&world.host, &crates, Action::Prove, Some(&[]));
    refused(&world, &crates, trial);
    for text in ["--trial", "rattle/snek_runner/image.sh"] {
        let mut injected = message(&crates);
        injected.text(text);
        refused(&world, &crates, injected);
    }
    let before = message(&crates);
    fs::remove_file(world.disk.path().join("low/src/spare.txt")).unwrap();
    refused(&world, &crates, before);
    write(world.disk.path(), TWO);
    let before = message(&crates);
    fs::write(world.disk.path().join("low/src/inner.rt"), "pub fn two() -> u8 { 4 }\n").unwrap();
    refused(&world, &crates, before);
    write_source(&world);
    let mut hidden = world.crates(1);
    assert!(hidden[0].is_foreign);
    hidden[0].is_foreign = false;
    refused(&world, &hidden, message(&hidden));
    fs::remove_file(world.disk.path().join("low/src/main.rt")).unwrap();
    let library = world.crates(1);
    let (actual, _) = graph::run(&world.host, &library, Action::Prove, message(&library)).unwrap();
    assert_eq!(actual, [Verdict::Conditional(vec!["low".into()], None)]);
    fn write_source(world: &World) {
        write(
            world.disk.path(),
            "unsafe extern \"C\" { pub safe fn far() -> u8; }\npub fn two() -> u8 { 4 }\n",
        );
    }
}
