//! Checks a whole module: each function of LLVM's against one of MIR's, from the exports on, and what the functions share.
//!
//! A call is taken to do what the function that it names does. That function is then checked too, so the claim is by induction over
//! the calls that a program has made.

use crate::form::Form;
use crate::layout::{Layouts, Shape};
use crate::llvm::{self, Function, Initial, Instruction, Operand as Llvm, Target, Ty as Type_};
use crate::lockstep;
use crate::rope::Rope;
use crate::source::Address;
use crate::term::{Node, Space, T, Terms, mask, signed};
use crate::walk::{
    Here, Notes, Object, Obligation, Owner, Place, Private, Reg, State, Step, Stop, Value, Walk,
    failed,
};
use mir2llvm::web::Description;
use rattle_ir::arms;
use rattle_ir::syntax::{Constant, Opened, Ty};
use rattle_ir::types::{Environment, HEAP, Id, Result, Type, Types, lookup, pick};
use rattle_lower::lines::Lines;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::rc::Rc;

/// The source of a value in a boundary shell.  Keeping this separate from
/// MIR's values makes the shell check an independent data-flow check of the
/// emitted LLVM text.
#[derive(Clone, Debug, PartialEq, Eq)]
enum BoundaryOrigin {
    Parameter(usize, u64),
    Result,
    CallWhole,
    CallPart(usize),
    Aggregate(Vec<BoundaryOrigin>),
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum BoundaryPointer {
    Parameter(usize, u64),
    Result(u64),
    Stack(usize, u64),
    Substituted(usize, u64, u64),
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum BoundaryBool {
    Null(usize),
    NonZero(usize),
    And(Box<BoundaryBool>, Box<BoundaryBool>),
    Unknown,
}

struct BoundaryCall {
    result: usize,
    origins: Vec<BoundaryOrigin>,
    name: String,
}

#[derive(Default)]
struct BoundaryFlow {
    values: HashMap<usize, BoundaryOrigin>,
    pointers: HashMap<usize, BoundaryPointer>,
    bools: HashMap<usize, BoundaryBool>,
    memory: HashMap<(usize, u64), BoundaryOrigin>,
    calls: Vec<(usize, usize, Vec<BoundaryOrigin>, Vec<BoundaryPointer>)>,
    external_calls: Vec<BoundaryCall>,
    switches: Vec<(BoundaryOrigin, Vec<u128>)>,
    returns: Vec<BoundaryOrigin>,
}

/// What a function that finds its way by a table is for.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Purpose {
    /// A method by its number, its own generic arguments, and the types of the arguments and the result.
    Call(usize, Vec<Id>, Vec<Id>, Id),
    Pointer(usize, Vec<Id>),
    Constant(usize, Id),
}

/// Something in MIR that LLVM has a name for.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Symbol {
    Function(String, Vec<Id>),
    /// A trait, the part of the table's witness that is of it, and what for.
    Dispatch(String, Option<usize>, Purpose),
    Static(String),
    ThreadLocal(String),
    Table(Id),
    /// LLVM's name.
    Named(String),
}

/// A place that tells the tables of a trait apart, and which it has a case for.
pub struct Table<'p> {
    pub trait_name: String,
    pub part: Option<usize>,
    pub numbers: Vec<u128>,
    pub way: Way<'p>,
}

pub enum Way<'p> {
    /// The body of a `with_witness`, and what its terms are outside of it.
    Opened(&'p Opened, Environment),
    Dispatch(Purpose),
}

/// How far the walk through a function came.
#[derive(Clone, Debug)]
pub enum Outcome {
    /// To its end, so every goal is trivial, or left to a solver.
    Checked,
    /// All that calls or names it was checked, and never does so where MIR lets it get to.
    Unreached,
    /// There is no rule for something, and where that is.
    Refused(String, Option<Place>),
    /// The two differ, and where they do.
    Failed(String, Option<Place>),
}

#[derive(Clone, Debug)]
pub struct Report {
    /// LLVM's name.
    pub name: String,
    /// What it is in MIR.
    pub path: String,
    pub outcome: Outcome,
    /// What a solver has to prove. If the last pass stopped, it has the goals before that. The passes that learn come first and leave no
    /// goals, so what stops one of them stands alone.
    pub obligations: Vec<Obligation>,
}

impl Report {
    /// Says where each statement is written, if these lines have it.
    pub fn add_lines(&mut self, lines: &Lines) {
        let own = match &mut self.outcome {
            Outcome::Refused(_, place) | Outcome::Failed(_, place) => place.as_mut(),
            Outcome::Checked | Outcome::Unreached => None,
        };
        let goals = self.obligations.iter_mut();
        for it in goals.filter_map(|it| it.place.as_mut()).chain(own) {
            it.written = (|| {
                let written = lines.0.get(it.function.as_ref()?)?;
                let line = (*written.statements.get(it.statement?)?)?;
                Some(format!("{}:{line}", written.file))
            })();
        }
    }
}

/// The function whose answer is only a hint, and which has no translation of its own.
const HAS_KEPT: &str = "heap::alloc::kept::has";

pub struct Module<'p> {
    pub terms: Terms,
    pub types: Types<'p>,
    pub layouts: Layouts,
    pub forms: HashMap<Id, Rc<Form>>,
    pub llvm: &'p llvm::Module,
    numbers: HashMap<Symbol, u32>,
    symbols: Vec<Symbol>,
    /// LLVM's name for each.
    pub names: HashMap<Symbol, String>,
    /// What has its bytes in a space of its own, for people.
    pub values: HashMap<Space, String>,
    owners: HashMap<String, Symbol>,
    queue: VecDeque<(Symbol, String)>,
    /// The witness of each table.
    pub tables: BTreeMap<u128, Id>,
    opened: Vec<Table<'p>>,
    pub compares_tables: bool,
    /// The functions whose address something takes, and the types of the arguments and the result of each call by a pointer.
    pointers: BTreeSet<(String, Vec<Id>)>,
    pointer_calls: BTreeSet<(Vec<Id>, Id)>,
    /// Where the walk through this item is, and the goals that it left so far.
    pub here: Here<'p>,
    pub obligations: Vec<Obligation>,
    c_exports: BTreeMap<String, String>,
    c_imports: BTreeMap<String, String>,
    tables_space: Space,
}

impl<'p> Module<'p> {
    pub fn new(types: Types<'p>, llvm: &'p llvm::Module) -> Module<'p> {
        let mut terms = Terms::new(llvm.target.pointer_bits());
        let tables_space = terms.space();
        Module {
            terms,
            types,
            layouts: Layouts::new(llvm.target.pointer_bytes()),
            forms: HashMap::new(),
            llvm,
            numbers: HashMap::new(),
            symbols: Vec::new(),
            names: HashMap::new(),
            owners: HashMap::new(),
            queue: VecDeque::new(),
            tables: BTreeMap::new(),
            opened: Vec::new(),
            compares_tables: false,
            pointers: BTreeSet::new(),
            pointer_calls: BTreeSet::new(),
            here: Here::default(),
            obligations: Vec::new(),
            c_exports: BTreeMap::new(),
            c_imports: BTreeMap::new(),
            tables_space,
            values: HashMap::new(),
        }
    }

    // ---- Names

    fn number(&mut self, symbol: Symbol) -> T {
        let next = self.symbols.len() as u32;
        let number = *self.numbers.entry(symbol.clone()).or_insert(next);
        if number == next {
            self.symbols.push(symbol);
        }
        let word = self.terms.word();
        self.terms.intern(Node::Address(number), word)
    }

    /// The address of something in MIR, which is that of LLVM's once it is known which that is.
    pub fn address(&mut self, symbol: Symbol) -> T {
        match self.names.get(&symbol) {
            Some(name) => self.number(Symbol::Named(name.clone())),
            None => self.number(symbol),
        }
    }

    pub fn named(&mut self, name: &str) -> Result<T> {
        if !self.llvm.names.contains_key(name)
            && !self.llvm.globals.contains_key(name)
            && !self.is_declaration(name)
        {
            return Err(format!("LLVM's module has no {name}"));
        }
        Ok(self.number(Symbol::Named(name.into())))
    }

    pub fn is_declaration(&self, name: &str) -> bool {
        self.llvm.declarations.iter().any(|it| it.name == name)
            || matches!(
                name,
                "mir2llvm_allocate"
                    | "mir2llvm_allocate_zeroed"
                    | "mir2llvm_reallocate"
                    | "mir2llvm_deallocate"
                    | "mir2llvm_abort"
                    | "mir2llvm_holds"
                    | "mir2llvm_wait"
                    | "mir2llvm_wake"
                    | "mir2llvm_write"
                    | "mir2llvm_compare_bytes"
                    | "memcmp"
            )
    }

    pub(crate) fn is_runtime(&self, name: &str) -> bool {
        matches!(
            name,
            "mir2llvm_allocate"
                | "mir2llvm_allocate_zeroed"
                | "mir2llvm_reallocate"
                | "mir2llvm_deallocate"
                | "mir2llvm_abort"
                | "mir2llvm_holds"
                | "mir2llvm_wait"
                | "mir2llvm_wake"
                | "mir2llvm_write"
                | "mir2llvm_compare_bytes"
                | "memcmp"
        )
    }

    pub fn declaration(&self, name: &str) -> Option<&'p llvm::Declaration> {
        self.llvm.declarations.iter().find(|it| it.name == name)
    }

    /// From now on this name is for this, and somebody has to check that.
    pub fn bind(&mut self, symbol: &Symbol, name: &str) -> Step<()> {
        match (self.names.get(symbol), self.owners.get(name)) {
            (Some(it), _) if it == name => return Ok(()),
            (Some(it), _) => {
                return failed(format!("{} is both {it} and {name}", self.path(symbol)));
            }
            (None, Some(it)) => {
                return failed(format!(
                    "{name} is both {} and {}",
                    self.path(it),
                    self.path(symbol)
                ));
            }
            (None, None) => {}
        }
        if let Symbol::Table(witness) = symbol {
            let number = name.strip_prefix("table.").and_then(|it| it.parse().ok());
            let number = number.ok_or_else(|| Stop::Failed(format!("{name} is no table")))?;
            self.tables.insert(number, *witness);
        }
        self.names.insert(symbol.clone(), name.into());
        self.owners.insert(name.into(), symbol.clone());
        self.queue.push_back((symbol.clone(), name.into()));
        Ok(())
    }

    /// Binds two that stand in the same place, if they look alike. If that is wrong then a check fails later.
    pub fn guess(&mut self, mir: u32, llvm: u32) -> Step<()> {
        let (mir, llvm) = (
            self.symbols[mir as usize].clone(),
            self.symbols[llvm as usize].clone(),
        );
        let Symbol::Named(name) = llvm else {
            return Ok(());
        };
        let short = |path: &str| -> String {
            let end = path.rsplit("::").next().unwrap_or(path);
            end.chars()
                .map(|it| if it.is_ascii_alphanumeric() { it } else { '_' })
                .collect()
        };
        let is_like = |first: char, path: &str| {
            name.starts_with(first) && name.split_once('.').is_some_and(|it| it.1 == short(path))
        };
        let is_alike = match &mir {
            Symbol::Function(path, _) => is_like('f', path),
            Symbol::Static(path) => is_like('s', path),
            Symbol::ThreadLocal(path) => is_like('l', path),
            Symbol::Table(_) => name.starts_with("table."),
            Symbol::Dispatch(..) | Symbol::Named(_) => false,
        };
        if is_alike && !self.names.contains_key(&mir) && !self.owners.contains_key(&name) {
            self.bind(&mir, &name)?;
        }
        Ok(())
    }

    /// For people.
    pub fn path(&self, symbol: &Symbol) -> String {
        match symbol {
            Symbol::Function(path, arguments) => format!("{path}{}", self.types.names(arguments)),
            Symbol::Dispatch(name, ..) => format!("a `dyn` of {name}"),
            Symbol::Static(path) | Symbol::ThreadLocal(path) | Symbol::Named(path) => path.clone(),
            Symbol::Table(it) => format!("the table of {}", self.types.name(*it)),
        }
    }

    pub fn describe(&self, it: T) -> String {
        match self.terms.node(it) {
            Node::Address(number) => format!(
                "the address of {}",
                self.path(&self.symbols[*number as usize])
            ),
            Node::Load(space, _, offset) if self.values.contains_key(space) => {
                let end = offset + i64::from(self.terms.width(it) / 8);
                format!("bytes {offset}..{end} of {}", self.values[space])
            }
            Node::Load(space, address, offset) => format!(
                "{} bytes of memory {} at {} + {offset}",
                self.terms.width(it) / 8,
                space.0,
                self.short(*address)
            ),
            Node::Variable(number) => format!("the unknown {number}"),
            _ => self.short(it),
        }
    }

    fn short(&self, it: T) -> String {
        match self.terms.known(it) {
            Some(value) => value.to_string(),
            // An address that was loaded itself.
            None if matches!(self.terms.node(it), Node::Load(..)) => {
                format!("({})", self.describe(it))
            }
            None => format!("#{}", it.0),
        }
    }

    // ---- What terms need of a module

    pub fn tables_space(&self) -> Space {
        self.tables_space
    }

    /// A version of the memory as a number.
    pub fn in_space(&mut self, space: Space) -> T {
        self.terms.constant(space.0.into(), 32)
    }

    /// What LLVM calls a rounding.
    pub fn rounding(&self, name: &str) -> Option<&'static str> {
        Some(match name {
            "trunc" => "to zero",
            "floor" => "down",
            "ceil" => "up",
            "round" => "ties away",
            // `rint` isn't here, as it rounds as the thread does.
            "roundeven" => "ties even",
            _ => return None,
        })
    }

    pub fn static_type(&mut self, path: &str) -> Result<(Id, Rc<Shape>)> {
        let item = self.types.program.statics.get(path);
        let item = item.ok_or_else(|| format!("the static {path} isn't in the input"))?;
        let mut environment = Vec::new();
        self.types.add_terms(&item.terms, &mut environment, 0);
        let ty = self.types.resolve(item.ty, &environment)?;
        Ok((ty, self.shape(ty)?))
    }

    pub fn opens(&mut self, table: Table<'p>) {
        self.opened.push(table);
    }

    /// Rattle takes `usize` for `u64`, which they are only with 64 bits.
    pub(crate) fn are_same(&mut self, a: Id, b: Id) -> bool {
        a == b
            || self.are_same_in_rattle(a, b)
                && (self.llvm.target.pointer_bits() == 64 || self.is_pointer(a))
    }

    fn are_same_in_rattle(&mut self, a: Id, b: Id) -> bool {
        a == b
            || self.is_pointer(a) && self.is_pointer(b)
            || self.types.in_rattle(a) == self.types.in_rattle(b)
    }

    fn is_pointer(&self, it: Id) -> bool {
        matches!(self.types.get(it), Type::RawPointer | Type::NonNull)
    }

    /// Refuses a call of this function with other types than its own.
    pub fn takes(&mut self, path: &str, arguments: &[Id], types: &[Id], result: Id) -> Result<()> {
        let (own, own_result) = self.types_of(path, arguments)?;
        let mut pairs = own.iter().copied().zip(types.iter().copied());
        match own.len() == types.len()
            && self.are_same(own_result, result)
            && pairs.all(|(a, b)| self.are_same(a, b))
        {
            true => Ok(()),
            false => Err(format!("a call of {path} has other types than it")),
        }
    }

    /// Notes that something takes the address of this, if it is a function.
    pub fn points_to(&mut self, symbol: &Symbol) {
        if let Symbol::Function(path, arguments) = symbol {
            self.pointers.insert((path.clone(), arguments.clone()));
        }
    }

    /// Notes a call by a pointer.
    pub fn calls_pointer(&mut self, types: Vec<Id>, result: Id) {
        self.pointer_calls.insert((types, result));
    }

    /// Whether each call by a pointer has just the types of what can be there. Rattle's proof has them the same, but takes `usize` for
    /// `u64`. So with 32 bits, no function here may have the types of a call for Rattle alone.
    fn all_pointers(&mut self) -> Step<()> {
        for (path, arguments) in self.pointers.clone() {
            let (own, own_result) = self.types_of(&path, &arguments)?;
            for (types, result) in self.pointer_calls.clone() {
                let pairs = || own.iter().copied().zip(types.iter().copied());
                if own.len() == types.len()
                    && self.are_same_in_rattle(own_result, result)
                    && pairs().all(|(a, b)| self.are_same_in_rattle(a, b))
                    && !(self.are_same(own_result, result)
                        && pairs().all(|(a, b)| self.are_same(a, b)))
                {
                    return Err(format!(
                        "a call by a pointer may be of {path}, which has other types with 32 bits"
                    )
                    .into());
                }
            }
        }
        Ok(())
    }

    // ---- The whole module

    /// Checks all that these exports reach, and that this is all there is.
    pub fn check(&mut self, exports: &[String]) -> Vec<Report> {
        let mut reports = Vec::new();
        let mut done = HashSet::new();
        for path in exports {
            let name = mir2llvm::symbol(path);
            let outcome = self.export(path, &name);
            self.reports(
                &mut reports,
                name.clone(),
                format!("the export {path}"),
                outcome,
            );
            done.insert(name.clone());
        }
        let mut later: Vec<(Symbol, String)> = Vec::new();
        loop {
            let mut has_progress = false;
            while let Some((symbol, name)) = self.queue.pop_front() {
                let outcome = self.item(&symbol, &name);
                if let Err(Stop::Later(_)) = outcome {
                    // All of it runs again.
                    self.here = Here::default();
                    self.obligations.clear();
                    later.push((symbol, name));
                    continue;
                }
                has_progress = true;
                let path = self.path(&symbol);
                self.reports(&mut reports, name.clone(), path, outcome);
                done.insert(name);
            }
            if later.is_empty() {
                break;
            }
            if !has_progress {
                for (symbol, name) in std::mem::take(&mut later) {
                    let path = self.path(&symbol);
                    let why = "it asks for a table that no function names".to_string();
                    self.reports(&mut reports, name.clone(), path, Err(Stop::Refused(why)));
                    done.insert(name);
                }
                // They may have named more.
                continue;
            }
            self.queue.extend(std::mem::take(&mut later));
        }
        let tables = self.all_tables();
        self.reports(
            &mut reports,
            "tables".into(),
            "which tables each `dyn` can have".into(),
            tables,
        );
        if self.llvm.target.pointer_bits() != 64 {
            let pointers = self.all_pointers();
            self.reports(
                &mut reports,
                "pointers".into(),
                "which functions each call by a pointer can have".into(),
                pointers,
            );
        }
        // Whatever was checked calls and names only what was checked too, wherever MIR lets it get to.
        let is_all = reports
            .iter()
            .all(|it| matches!(it.outcome, Outcome::Checked));
        let functions = self.llvm.functions.iter();
        let functions = functions.map(|it| (&it.name, it.path.clone(), it.is_internal));
        // The parser takes no global that is seen outside.
        let globals = self.llvm.globals.iter();
        let globals = globals.map(|(name, _)| (name, None, true));
        for (name, path, is_internal) in functions.chain(globals) {
            if done.contains(name) {
                continue;
            }
            let outcome = match (is_internal, is_all) {
                (false, _) => {
                    Outcome::Failed("anyone can call it, and it isn't an export".into(), None)
                }
                (true, true) => Outcome::Unreached,
                (true, false) => {
                    Outcome::Refused("only what wasn't checked leads to it".into(), None)
                }
            };
            reports.push(Report {
                name: name.clone(),
                // A global has no path, but its name ends like it.
                path: path.unwrap_or_else(|| name.split('.').skip(1).collect()),
                outcome,
                obligations: Vec::new(),
            });
        }
        reports.sort_by(|a, b| a.name.cmp(&b.name));
        reports
    }

    /// Checks the wasm32 shells emitted by `web::emit`, then follows every
    /// fastcc function they reach with the same lockstep checker used for
    /// ordinary exports.  The shell check is intentionally structural and
    /// independent of `mir2llvm::web`'s emitter.
    pub fn check_web(&mut self, exports: &[String], description: &Description) -> Vec<Report> {
        let mut reports = Vec::new();
        let mut done = HashSet::new();
        for path in exports {
            let name = format!("web {path}");
            let outcome = self.web_export(path, &name, description);
            self.reports(
                &mut reports,
                name.clone(),
                format!("the web export {path}"),
                outcome,
            );
            done.insert(name);
        }
        let expected_drops: BTreeSet<String> = description
            .layouts
            .iter()
            .filter_map(|layout| layout.drop.clone())
            .collect();
        let actual_drops: BTreeSet<String> = self
            .llvm
            .functions
            .iter()
            .filter(|code| code.name.starts_with("drop "))
            .filter_map(|code| code.export_name.clone())
            .collect();
        if expected_drops != actual_drops {
            self.reports(
                &mut reports,
                "web drops".into(),
                "web drop entrypoints".into(),
                Err(Stop::Failed(
                    "web drop entrypoints differ from Description".into(),
                )),
            );
            done.insert("web drops".into());
        }
        let mut drop_number = 0;
        for code in &self.llvm.functions {
            if let Some(path) = code.name.strip_prefix("drop ") {
                let expected_name = format!("drop {drop_number}");
                let outcome = self.web_drop(path, &code.name, &expected_name);
                drop_number += 1;
                self.reports(
                    &mut reports,
                    code.name.clone(),
                    format!("the web drop {path}"),
                    outcome,
                );
                done.insert(code.name.clone());
            }
        }
        self.finish(reports, done)
    }

    /// Checks C `Binding` shells.  The wrapper itself is checked against the
    /// generated fastcc target, including the ABI attributes and boundary
    /// guards.  Its target is then sent through the ordinary MIR lockstep
    /// walk, so every reachable internal function remains covered.
    pub fn check_c(
        &mut self,
        exports: &[String],
        c_exports: &BTreeMap<String, String>,
        c_imports: &BTreeMap<String, String>,
    ) -> Vec<Report> {
        self.c_exports = c_exports.clone();
        self.c_imports = c_imports.clone();
        let mut reports = Vec::new();
        let mut done = HashSet::new();
        for path in exports {
            let Some(name) = self.c_exports.get(path) else {
                let name = mir2llvm::symbol(path);
                self.reports(
                    &mut reports,
                    name.clone(),
                    format!("the C export {path}"),
                    Err(Stop::Failed("the C export is absent from Binding".into())),
                );
                done.insert(name);
                continue;
            };
            let name = name.clone();
            let outcome = self.c_export(path, &name);
            self.reports(
                &mut reports,
                name.clone(),
                format!("the C export {path}"),
                outcome,
            );
            done.insert(name);
        }
        self.finish(reports, done)
    }

    fn finish(&mut self, mut reports: Vec<Report>, mut done: HashSet<String>) -> Vec<Report> {
        let mut later: Vec<(Symbol, String)> = Vec::new();
        loop {
            let mut has_progress = false;
            while let Some((symbol, name)) = self.queue.pop_front() {
                let outcome = self.item(&symbol, &name);
                if let Err(Stop::Later(_)) = outcome {
                    self.here = Here::default();
                    self.obligations.clear();
                    later.push((symbol, name));
                    continue;
                }
                has_progress = true;
                let path = self.path(&symbol);
                self.reports(&mut reports, name.clone(), path, outcome);
                done.insert(name);
            }
            if later.is_empty() {
                break;
            }
            if !has_progress {
                for (symbol, name) in std::mem::take(&mut later) {
                    let path = self.path(&symbol);
                    let why = "it asks for a table that no function names".to_string();
                    self.reports(
                        &mut reports,
                        name.clone(),
                        path.clone(),
                        Err(Stop::Refused(why.clone())),
                    );
                    done.insert(name);
                }
                continue;
            }
            self.queue.extend(std::mem::take(&mut later));
        }
        let tables = self.all_tables();
        self.reports(
            &mut reports,
            "tables".into(),
            "which tables each `dyn` can have".into(),
            tables,
        );
        if self.llvm.target.pointer_bits() != 64 {
            let pointers = self.all_pointers();
            self.reports(
                &mut reports,
                "pointers".into(),
                "which functions each call by a pointer can have".into(),
                pointers,
            );
        }
        let is_all = reports
            .iter()
            .all(|it| matches!(it.outcome, Outcome::Checked));
        let functions = self.llvm.functions.iter();
        let functions = functions.map(|it| (&it.name, it.path.clone(), it.is_internal));
        let globals = self.llvm.globals.iter();
        let globals = globals.map(|(name, _)| (name, None, true));
        for (name, path, is_internal) in functions.chain(globals) {
            if done.contains(name) {
                continue;
            }
            let outcome = match (is_internal, is_all) {
                (false, _) => {
                    Outcome::Failed("anyone can call it, and it isn't an export".into(), None)
                }
                (true, true) => Outcome::Unreached,
                (true, false) => {
                    Outcome::Refused("only what wasn't checked leads to it".into(), None)
                }
            };
            reports.push(Report {
                name: name.clone(),
                path: path.unwrap_or_else(|| name.split('.').skip(1).collect()),
                outcome,
                obligations: Vec::new(),
            });
        }
        reports.sort_by(|a, b| a.name.cmp(&b.name));
        reports
    }

    fn boundary_flow(&self, code: &Function) -> BoundaryFlow {
        let mut flow = BoundaryFlow::default();
        for parameter in &code.parameters {
            let origin = if parameter
                .attributes
                .iter()
                .any(|it| matches!(it, llvm::Attribute::SRet(_)))
            {
                BoundaryOrigin::Result
            } else {
                BoundaryOrigin::Parameter(parameter.register, 0)
            };
            flow.values.insert(parameter.register, origin.clone());
            if parameter.ty == Type_::Pointer {
                let pointer = if matches!(origin, BoundaryOrigin::Result) {
                    BoundaryPointer::Result(0)
                } else {
                    BoundaryPointer::Parameter(parameter.register, 0)
                };
                flow.pointers.insert(parameter.register, pointer);
            }
        }

        for (block, lines) in code.blocks.iter().enumerate() {
            for line in lines {
                let value = |operand: &Llvm, flow: &BoundaryFlow| match operand {
                    Llvm::Register(register) => flow
                        .values
                        .get(register)
                        .cloned()
                        .unwrap_or(BoundaryOrigin::Unknown),
                    _ => BoundaryOrigin::Unknown,
                };
                let pointer = |operand: &Llvm, flow: &BoundaryFlow| match operand {
                    Llvm::Register(register) => flow
                        .pointers
                        .get(register)
                        .cloned()
                        .unwrap_or(BoundaryPointer::Unknown),
                    _ => BoundaryPointer::Unknown,
                };
                let set =
                    |flow: &mut BoundaryFlow, line: &crate::llvm::Line, origin: BoundaryOrigin| {
                        if let Some(register) = line.result {
                            flow.values.insert(register, origin);
                        }
                    };
                match &line.does {
                    Instruction::Alloca(..) => {
                        if let Some(register) = line.result {
                            flow.pointers
                                .insert(register, BoundaryPointer::Stack(register, 0));
                        }
                    }
                    Instruction::Step(_, from, (_, Llvm::Number(offset))) => {
                        if let Some(register) = line.result {
                            let own = match pointer(from, &flow) {
                                BoundaryPointer::Parameter(parameter, at) => {
                                    BoundaryPointer::Parameter(
                                        parameter,
                                        at.saturating_add(*offset as u64),
                                    )
                                }
                                BoundaryPointer::Result(at) => {
                                    BoundaryPointer::Result(at.saturating_add(*offset as u64))
                                }
                                BoundaryPointer::Stack(root, at) => {
                                    BoundaryPointer::Stack(root, at.saturating_add(*offset as u64))
                                }
                                BoundaryPointer::Substituted(parameter, at, align) => {
                                    BoundaryPointer::Substituted(
                                        parameter,
                                        at.saturating_add(*offset as u64),
                                        align,
                                    )
                                }
                                BoundaryPointer::Unknown => BoundaryPointer::Unknown,
                            };
                            flow.pointers.insert(register, own);
                        }
                    }
                    Instruction::Cast(llvm::Cast::IntToPtr, _, _, _) => {
                        if let Some(register) = line.result {
                            flow.pointers.insert(register, BoundaryPointer::Unknown);
                        }
                    }
                    Instruction::Cast(_, _, (ty, operand), _) => {
                        let own = value(operand, &flow);
                        set(&mut flow, line, own);
                        if *ty == Type_::Pointer
                            && let Some(register) = line.result
                        {
                            flow.pointers.insert(register, pointer(operand, &flow));
                        }
                    }
                    Instruction::Load { from, .. } => {
                        let own = match pointer(from, &flow) {
                            BoundaryPointer::Parameter(parameter, at) => {
                                BoundaryOrigin::Parameter(parameter, at)
                            }
                            BoundaryPointer::Result(at) => {
                                if let Some(value) = flow.memory.get(&(usize::MAX, at)) {
                                    value.clone()
                                } else {
                                    BoundaryOrigin::Result
                                }
                            }
                            BoundaryPointer::Stack(root, at) => flow
                                .memory
                                .get(&(root, at))
                                .cloned()
                                .or_else(|| {
                                    flow.memory
                                        .get(&(root, 0))
                                        .and_then(|it| shift_origin(it, at))
                                })
                                .unwrap_or(BoundaryOrigin::Unknown),
                            BoundaryPointer::Substituted(parameter, at, _) => {
                                BoundaryOrigin::Parameter(parameter, at)
                            }
                            BoundaryPointer::Unknown => BoundaryOrigin::Unknown,
                        };
                        set(&mut flow, line, own);
                    }
                    Instruction::Store {
                        value: (_, own),
                        to,
                        ..
                    } => {
                        let key = match pointer(to, &flow) {
                            BoundaryPointer::Stack(root, at) => (root, at),
                            BoundaryPointer::Result(at) => (usize::MAX, at),
                            _ => continue,
                        };
                        flow.memory.insert(key, value(own, &flow));
                    }
                    Instruction::Compare(how, ty, left, right) => {
                        let bool = match (how, ty, left, right) {
                            (
                                llvm::Compare::Eq,
                                Type_::Pointer,
                                Llvm::Register(register),
                                Llvm::Number(0),
                            )
                            | (
                                llvm::Compare::Eq,
                                Type_::Pointer,
                                Llvm::Number(0),
                                Llvm::Register(register),
                            ) => match pointer(&Llvm::Register(*register), &flow) {
                                BoundaryPointer::Parameter(parameter, _) => {
                                    BoundaryBool::Null(parameter)
                                }
                                _ => BoundaryBool::Unknown,
                            },
                            (
                                llvm::Compare::Ne,
                                Type_::Int(64),
                                Llvm::Register(register),
                                Llvm::Number(0),
                            )
                            | (
                                llvm::Compare::Ne,
                                Type_::Int(64),
                                Llvm::Number(0),
                                Llvm::Register(register),
                            ) => match value(&Llvm::Register(*register), &flow) {
                                BoundaryOrigin::Parameter(parameter, _) => {
                                    BoundaryBool::NonZero(parameter)
                                }
                                _ => BoundaryBool::Unknown,
                            },
                            _ => BoundaryBool::Unknown,
                        };
                        if let Some(register) = line.result {
                            flow.bools.insert(register, bool);
                        }
                    }
                    Instruction::Binary(llvm::Integer::And, _, Type_::Int(1), left, right) => {
                        let bool = BoundaryBool::And(
                            Box::new(match left {
                                Llvm::Register(register) => flow
                                    .bools
                                    .get(register)
                                    .cloned()
                                    .unwrap_or(BoundaryBool::Unknown),
                                _ => BoundaryBool::Unknown,
                            }),
                            Box::new(match right {
                                Llvm::Register(register) => flow
                                    .bools
                                    .get(register)
                                    .cloned()
                                    .unwrap_or(BoundaryBool::Unknown),
                                _ => BoundaryBool::Unknown,
                            }),
                        );
                        if let Some(register) = line.result {
                            flow.bools.insert(register, bool);
                        }
                    }
                    Instruction::Select((_, condition), (_, yes), (_, no)) => {
                        let own = match (yes, no) {
                            (Llvm::Register(yes), Llvm::Register(no)) => {
                                let left = value(&Llvm::Register(*yes), &flow);
                                let right = value(&Llvm::Register(*no), &flow);
                                if left == right {
                                    left
                                } else {
                                    BoundaryOrigin::Unknown
                                }
                            }
                            (Llvm::Register(yes), Llvm::Number(_))
                            | (Llvm::Number(_), Llvm::Register(yes)) => {
                                match pointer(&Llvm::Register(*yes), &flow) {
                                    BoundaryPointer::Parameter(parameter, at) => {
                                        BoundaryOrigin::Parameter(parameter, at)
                                    }
                                    BoundaryPointer::Substituted(parameter, at, _) => {
                                        BoundaryOrigin::Parameter(parameter, at)
                                    }
                                    _ => BoundaryOrigin::Unknown,
                                }
                            }
                            _ => BoundaryOrigin::Unknown,
                        };
                        set(&mut flow, line, own);
                        if let Some(register) = line.result {
                            let condition = match condition {
                                Llvm::Register(register) => flow
                                    .bools
                                    .get(register)
                                    .cloned()
                                    .unwrap_or(BoundaryBool::Unknown),
                                _ => BoundaryBool::Unknown,
                            };
                            let yes_pointer = pointer(yes, &flow);
                            let no_pointer = pointer(no, &flow);
                            let own = match (condition, yes_pointer, no_pointer) {
                                (
                                    BoundaryBool::Null(parameter),
                                    BoundaryPointer::Parameter(p, at),
                                    BoundaryPointer::Unknown,
                                )
                                | (
                                    BoundaryBool::Null(parameter),
                                    BoundaryPointer::Unknown,
                                    BoundaryPointer::Parameter(p, at),
                                ) if parameter == p => BoundaryPointer::Substituted(
                                    parameter,
                                    at,
                                    constant_alignment(&line.text),
                                ),
                                _ => BoundaryPointer::Unknown,
                            };
                            if !matches!(own, BoundaryPointer::Unknown) {
                                flow.pointers.insert(register, own);
                            }
                        }
                    }
                    Instruction::ExtractValue(whole, index) => {
                        let own = match value(whole, &flow) {
                            BoundaryOrigin::Aggregate(values) => values
                                .get(*index)
                                .cloned()
                                .unwrap_or(BoundaryOrigin::Unknown),
                            BoundaryOrigin::CallWhole => BoundaryOrigin::CallPart(*index),
                            _ => BoundaryOrigin::Unknown,
                        };
                        set(&mut flow, line, own);
                    }
                    Instruction::InsertValue(_, whole, (_, part), index) => {
                        let mut values = match value(whole, &flow) {
                            BoundaryOrigin::Aggregate(values) => values,
                            _ => Vec::new(),
                        };
                        if values.len() <= *index {
                            values.resize(*index + 1, BoundaryOrigin::Unknown);
                        }
                        values[*index] = value(part, &flow);
                        set(&mut flow, line, BoundaryOrigin::Aggregate(values));
                    }
                    Instruction::Call {
                        is_fast,
                        callee,
                        result,
                        arguments,
                        ..
                    } => {
                        let result_register = line.result.unwrap_or(usize::MAX);
                        if let Some(register) = line.result {
                            let own = match result {
                                Type_::Struct(parts) => BoundaryOrigin::Aggregate(
                                    (0..parts.len()).map(BoundaryOrigin::CallPart).collect(),
                                ),
                                Type_::Void => BoundaryOrigin::Unknown,
                                _ => BoundaryOrigin::CallWhole,
                            };
                            flow.values.insert(register, own);
                        }
                        let values: Vec<_> = arguments
                            .iter()
                            .map(|it| value(&it.value.1, &flow))
                            .collect();
                        let pointers: Vec<_> = arguments
                            .iter()
                            .map(|it| pointer(&it.value.1, &flow))
                            .collect();
                        if let Llvm::Global(name, 0) = callee {
                            flow.external_calls.push(BoundaryCall {
                                result: result_register,
                                origins: values.clone(),
                                name: name.clone(),
                            });
                        }
                        if *is_fast {
                            flow.calls.push((block, result_register, values, pointers));
                        }
                    }
                    Instruction::Switch((_, own), _, cases) => {
                        flow.switches.push((
                            value(own, &flow),
                            cases.iter().map(|(tag, _)| *tag).collect(),
                        ));
                    }
                    Instruction::Return(own) => {
                        let returned = own.as_ref().map_or_else(
                            || {
                                let mut parts: Vec<_> = flow
                                    .memory
                                    .iter()
                                    .filter_map(|(&(root, at), value)| {
                                        (root == usize::MAX).then_some((at, value.clone()))
                                    })
                                    .collect();
                                parts.sort_by_key(|it| it.0);
                                match parts.as_slice() {
                                    [] => BoundaryOrigin::Unknown,
                                    [(0, value)] => value.clone(),
                                    _ => BoundaryOrigin::Aggregate(
                                        parts.into_iter().map(|(_, value)| value).collect(),
                                    ),
                                }
                            },
                            |it| value(&it.1, &flow),
                        );
                        flow.returns.push(returned);
                    }
                    Instruction::Phi(_, values) => {
                        let origins: Vec<_> =
                            values.iter().map(|(it, _)| value(it, &flow)).collect();
                        let own = origins.first().cloned().unwrap_or(BoundaryOrigin::Unknown);
                        let same = origins.iter().all(|it| *it == own);
                        set(
                            &mut flow,
                            line,
                            if same { own } else { BoundaryOrigin::Unknown },
                        );
                    }
                    _ => {}
                }
            }
        }
        flow
    }

    fn web_drop(&mut self, path: &str, name: &str, expected_name: &str) -> Step<()> {
        let code = self.code(name)?;
        if code.is_fast
            || code.is_internal
            || code.result != Type_::Void
            || code.parameters.len() != 1
        {
            return failed("a web drop has another ABI");
        }
        let parameter = &code.parameters[0];
        if parameter.ty != Type_::Pointer || parameter.noalias || !parameter.attributes.is_empty() {
            return failed("a web drop has another parameter ABI");
        }
        let target = self
            .llvm
            .functions
            .iter()
            .find(|it| it.path.as_deref() == Some(path) && it.is_fast && it.is_internal)
            .ok_or_else(|| Stop::Failed(format!("the web drop has no fastcc target for {path}")))?;
        if code.export_name.as_deref() != Some(expected_name) {
            return failed("a web drop has another public name");
        }
        let calls: Vec<_> = code
            .blocks
            .iter()
            .flatten()
            .filter_map(|line| match &line.does {
                Instruction::Call {
                    is_fast: true,
                    callee: Llvm::Global(callee, 0),
                    arguments,
                    result,
                    ..
                } if callee == &target.name => Some((arguments, result)),
                _ => None,
            })
            .collect();
        if calls.len() != 1
            || calls[0].1 != &target.result
            || calls[0].0.len() != target.parameters.len()
            || !matches!(
                calls[0].0.first().map(|it| &it.value.1),
                Some(Llvm::Register(register)) if *register == parameter.register
            )
        {
            return failed("a web drop has another fastcc call");
        }
        self.bind(&Symbol::Function(path.into(), Vec::new()), &target.name)?;
        Ok(())
    }

    fn web_export(&mut self, path: &str, name: &str, description: &Description) -> Step<()> {
        let code = self.code(name)?;
        if code.is_fast || code.is_internal {
            return failed("a web export has another calling convention");
        }
        let function = description
            .functions
            .iter()
            .find(|it| it.path == path)
            .ok_or_else(|| Stop::Failed(format!("web description has no function {path}")))?;
        if code.export_name.as_deref() != Some(function.export.as_str()) {
            return failed("a web export has another public name");
        }
        let (types, result) = self.types_of(path, &[])?;
        if types.len() != function.parameters.len() {
            return failed("a web export has another number of parameters");
        }
        let mut expected: Vec<(Type_, Option<&str>)> = Vec::new();
        if self.types.get(result) != &Type::Unit && self.by_value(result).is_none() {
            expected.push((Type_::Pointer, None));
        }
        for (ty, described) in types.iter().zip(&function.parameters) {
            if described.lent.is_some() {
                expected.extend([(Type_::Pointer, None), (Type_::Int(32), None)]);
            } else if let Some((own, extension)) = self.by_value(*ty) {
                expected.push((own, extension));
            } else {
                expected.push((Type_::Pointer, None));
            }
        }
        let mut parameters = code.parameters.iter();
        for (ty, extension) in &expected {
            let Some(parameter) = parameters.next() else {
                return failed("a web export has too few parameters");
            };
            if parameter.ty != *ty
                || parameter.noalias
                || parameter.extension.as_deref() != *extension
                || parameter
                    .attributes
                    .iter()
                    .any(|it| !matches!(it, llvm::Attribute::ZeroExt | llvm::Attribute::SignExt))
            {
                return failed("a web export parameter has another ABI");
            }
        }
        let result_type = self.by_value(result);
        if code.result
            != result_type
                .as_ref()
                .map(|it| it.0.clone())
                .unwrap_or(Type_::Void)
            || code.extension.as_deref() != result_type.as_ref().and_then(|it| it.1)
        {
            return failed("a web export has another result ABI");
        }
        if parameters.next().is_some() {
            return failed("a web export has too many parameters");
        }
        let target = self
            .llvm
            .functions
            .iter()
            .find(|it| it.path.as_deref() == Some(path) && it.is_fast && it.is_internal)
            .ok_or_else(|| {
                Stop::Failed(format!("the web export has no fastcc target for {path}"))
            })?;
        let mut calls = Vec::new();
        for block in &code.blocks {
            for line in block {
                if let Instruction::Call {
                    is_fast: true,
                    callee: Llvm::Global(callee, 0),
                    arguments,
                    result,
                    ..
                } = &line.does
                {
                    if callee != &target.name {
                        return failed("a web export calls another fastcc function");
                    }
                    if *result != target.result || arguments.len() != target.parameters.len() {
                        return failed("a web export call has another signature");
                    }
                    calls.push(line);
                } else if matches!(&line.does, Instruction::Call { .. }) {
                    return failed("a web export has another number of fastcc calls");
                }
            }
        }
        if calls.len() != 1 {
            return failed("a web export has another number of fastcc calls");
        }
        self.check_boundary_call(code, target, &types, result, true)?;
        self.bind(&Symbol::Function(path.into(), Vec::new()), &target.name)?;
        Ok(())
    }

    fn c_export(&mut self, path: &str, name: &str) -> Step<()> {
        let code = self.code(name)?;
        if code.is_fast || code.is_internal {
            return failed("a C export has another calling convention");
        }
        if code.path.as_deref() != Some(path) {
            return failed("a C export has another Binding path");
        }
        let (types, result) = self.types_of(path, &[])?;
        let target = self
            .llvm
            .functions
            .iter()
            .find(|it| it.path.as_deref() == Some(path) && it.is_fast && it.is_internal)
            .ok_or_else(|| Stop::Failed(format!("the C export has no fastcc target for {path}")))?;
        self.check_c_attributes(code, &types, result)?;
        self.check_c_marshal(code, &types)?;
        self.check_boundary_call(code, target, &types, result, false)?;
        self.check_c_guards(code, &types)?;
        self.check_c_result(code, target, result)?;
        self.bind(&Symbol::Function(path.into(), Vec::new()), &target.name)?;
        Ok(())
    }

    fn import(&self, code: &Function, expected_name: &str) -> Step<()> {
        let calls: Vec<_> = code
            .blocks
            .iter()
            .flatten()
            .filter_map(|line| match &line.does {
                Instruction::Call {
                    is_fast: false,
                    callee: Llvm::Global(name, 0),
                    result,
                    result_attributes,
                    arguments,
                } if self.declaration(name).is_some() && !self.is_runtime(name) => {
                    Some((name, result, result_attributes, arguments))
                }
                _ => None,
            })
            .collect();
        if calls.len() != 1 {
            return failed("an import shim has another number of external calls");
        }
        let (name, result, result_attributes, arguments) = calls[0];
        if name != expected_name {
            return failed("an import shim calls another Binding symbol");
        }
        if let Some(declaration) = self.declaration(name) {
            if declaration.result != *result
                || declaration.result_attributes != *result_attributes
                || declaration.parameters.len() != arguments.len()
            {
                return failed("an import shim disagrees with its C declaration");
            }
            if declaration
                .parameters
                .iter()
                .zip(arguments)
                .any(|(parameter, argument)| {
                    parameter.ty != argument.value.0 || parameter.attributes != argument.attributes
                })
            {
                return failed("an import shim has another C parameter type");
            }
        }
        let flow = self.boundary_flow(code);
        let Some(call) = flow
            .external_calls
            .iter()
            .find(|call| self.declaration(&call.name).is_some() && !self.is_runtime(&call.name))
        else {
            return failed("an import shim has no data-flow record");
        };
        self.check_boundary_origins(
            code,
            &call.origins,
            "an import shim passes direct arguments in another order",
            false,
        )?;
        let returned = flow
            .returns
            .last()
            .ok_or_else(|| Stop::Failed("an import shim has no return value".into()))?;
        if call.result != usize::MAX {
            let right = matches!(returned, BoundaryOrigin::CallWhole)
                || matches!(returned, BoundaryOrigin::Aggregate(parts) if parts.iter().enumerate().all(|(index, it)| matches!(it, BoundaryOrigin::CallPart(at) if *at == index)));
            if !right {
                return failed("an import shim fabricates its external result");
            }
        }
        let returns = code
            .blocks
            .iter()
            .flatten()
            .filter(|line| matches!(line.does, Instruction::Return(_)));
        if returns.count() != 1 {
            return failed("an import shim has no single return");
        }
        Ok(())
    }

    fn check_c_attributes(&mut self, code: &Function, types: &[Id], result: Id) -> Step<()> {
        let result_shape = self.shape(result)?;
        if let Some((ty, extension)) = self.by_value(result)
            && (code.result != ty || code.extension.as_deref() != extension)
        {
            return failed("a C export has a wrong result extension");
        }
        let has_sret = code
            .parameters
            .iter()
            .flat_map(|it| &it.attributes)
            .any(|it| matches!(it, llvm::Attribute::SRet(_)));
        // The x86-64 and AAPCS64 C conventions return small aggregates in
        // registers.  Larger aggregates use the caller-provided result slot.
        let needs_sret = self.types.get(result) != &Type::Unit && result_shape.size > 16;
        if has_sret != needs_sret {
            return failed("a C aggregate result has the wrong sret convention");
        }
        if has_sret {
            let right = code.parameters.iter().any(|it| {
                it.attributes.iter().any(|attribute| {
                    matches!(attribute, llvm::Attribute::SRet(bytes) if *bytes == result_shape.size)
                })
            });
            if !right {
                return failed("a C export's sret size disagrees with its MIR result");
            }
        }
        for parameter in &code.parameters {
            for attribute in &parameter.attributes {
                match attribute {
                    llvm::Attribute::SRet(bytes) | llvm::Attribute::ByVal(bytes) => {
                        if *bytes == 0 || parameter.ty != Type_::Pointer {
                            return failed("a C export has an invalid aggregate attribute");
                        }
                    }
                    llvm::Attribute::Align(align) if !align.is_power_of_two() || *align > 8 => {
                        return failed("a C export has an invalid alignment attribute");
                    }
                    llvm::Attribute::AlignStack(align) if *align != 8 => {
                        return failed("a C export has an invalid stack alignment attribute");
                    }
                    llvm::Attribute::ZeroExt | llvm::Attribute::SignExt
                        if !matches!(parameter.ty, Type_::Int(1 | 8 | 16)) =>
                    {
                        return failed("a C export extends a non-scalar parameter");
                    }
                    llvm::Attribute::ZeroExt | llvm::Attribute::SignExt => {}
                    _ => {}
                }
            }
            if let Some(llvm::Attribute::SRet(bytes)) = parameter
                .attributes
                .iter()
                .find(|it| matches!(it, llvm::Attribute::SRet(_)))
            {
                let align = parameter.attributes.iter().find_map(|it| match it {
                    llvm::Attribute::Align(align) => Some(*align),
                    _ => None,
                });
                if *bytes != result_shape.size || align != Some(result_shape.align) {
                    return failed(
                        "a C export's sret size or alignment disagrees with its MIR result",
                    );
                }
            }
            if parameter
                .attributes
                .iter()
                .any(|it| matches!(it, llvm::Attribute::ByVal(_)))
                && !parameter
                    .attributes
                    .iter()
                    .any(|it| matches!(it, llvm::Attribute::Align(8)))
            {
                return failed("a C export's byval argument has another alignment");
            }
        }
        // Narrow scalar parameters are the one place where the C wrapper has
        // a caller-visible extension.  Match each scalar MIR parameter in
        // order, leaving aggregate and slice parameters to the call signature.
        let mut next = 0;
        for &ty in types {
            let Some((register, extension)) = self.by_value(ty) else {
                continue;
            };
            let Some(parameter) = code.parameters[next..].iter().find(|it| it.ty == register)
            else {
                continue;
            };
            if parameter.extension.as_deref() != extension {
                return failed("a C export has a wrong scalar extension");
            }
            next += 1;
        }
        Ok(())
    }

    fn check_boundary_call(
        &mut self,
        code: &Function,
        target: &Function,
        types: &[Id],
        result: Id,
        web: bool,
    ) -> Step<()> {
        let mut calls = Vec::new();
        for line in code.blocks.iter().flatten() {
            if let Instruction::Call {
                is_fast: true,
                callee: Llvm::Global(callee, 0),
                result: own,
                arguments,
                ..
            } = &line.does
            {
                if callee != &target.name {
                    return failed(if web {
                        "a web export calls another fastcc function"
                    } else {
                        "a C export calls another fastcc function"
                    });
                }
                if *own != target.result || arguments.len() != target.parameters.len() {
                    return failed(if web {
                        "a web export call has another signature"
                    } else {
                        "a C export call has another signature"
                    });
                }
                if arguments.iter().any(|it| !it.attributes.is_empty()) {
                    return failed("a boundary call has ABI attributes");
                }
                if arguments
                    .iter()
                    .zip(&target.parameters)
                    .any(|(argument, parameter)| argument.value.0 != parameter.ty)
                {
                    return failed("a boundary call has another parameter type");
                }
                calls.push((line, arguments));
            } else if let Instruction::Call { callee, .. } = &line.does
                && (web || !matches!(callee, Llvm::Global(name, 0) if name == "mir2llvm_abort"))
            {
                return failed(if web {
                    "a web export has another number of fastcc calls"
                } else {
                    "a C export has an unexpected call"
                });
            }
        }
        if calls.len() != 1 {
            return failed(if web {
                "a web export has another number of fastcc calls"
            } else {
                "a C export has another number of fastcc calls"
            });
        }
        let mut flow = self.boundary_flow(code);
        if web {
            // The web shell always exposes an output pointer for an aggregate
            // result.  The fastcc target consumes that pointer only when its
            // own result is returned in memory.  Identify the shell's first
            // parameter from the MIR result convention, rather than guessing
            // from whether the call happens to use a pointer.
            let result_is_memory =
                self.types.get(result) != &Type::Unit && self.by_value(result).is_none();
            if result_is_memory {
                let Some(parameter) = code.parameters.first() else {
                    return failed("a web indirect result has no output parameter");
                };
                if parameter.ty != Type_::Pointer {
                    return failed("a web indirect result has a non-pointer output");
                }
                flow.values
                    .insert(parameter.register, BoundaryOrigin::Result);
                flow.pointers
                    .insert(parameter.register, BoundaryPointer::Result(0));
                for (_, _, origins, pointers) in &mut flow.calls {
                    for (origin, pointer) in origins.iter_mut().zip(pointers.iter_mut()) {
                        if matches!(origin, BoundaryOrigin::Parameter(register, 0) if *register == parameter.register)
                        {
                            *origin = BoundaryOrigin::Result;
                        }
                        if matches!(pointer, BoundaryPointer::Parameter(register, 0) if *register == parameter.register)
                        {
                            *pointer = BoundaryPointer::Result(0);
                        }
                    }
                }
            }
            let result_parameters: HashSet<_> = flow
                .pointers
                .iter()
                .filter_map(|(register, pointer)| {
                    matches!(pointer, BoundaryPointer::Result(_)).then_some(*register)
                })
                .collect();
            for pointer in flow.pointers.values_mut() {
                if let BoundaryPointer::Parameter(parameter, at) = *pointer
                    && result_parameters.contains(&parameter)
                {
                    *pointer = BoundaryPointer::Result(at);
                }
            }
            for line in code.blocks.iter().flatten() {
                let Instruction::Store {
                    value: (_, own),
                    to: Llvm::Register(to),
                    ..
                } = &line.does
                else {
                    continue;
                };
                let BoundaryPointer::Result(at) = flow
                    .pointers
                    .get(to)
                    .cloned()
                    .unwrap_or(BoundaryPointer::Unknown)
                else {
                    continue;
                };
                let Some(register) = (match own {
                    Llvm::Register(register) => Some(register),
                    _ => None,
                }) else {
                    continue;
                };
                if let Some(origin) = flow.values.get(register).cloned() {
                    flow.memory.insert((usize::MAX, at), origin);
                }
            }
        }
        let (_, _, origins, pointers) = flow
            .calls
            .iter()
            .find(|(_, _, own, _)| own.len() == calls[0].1.len())
            .ok_or_else(|| Stop::Failed("the boundary call has no data-flow record".into()))?;
        if let Ok(expected_origins) = self.expected_boundary_origins(code, types, result, web)
            && (origins.len() != expected_origins.len()
                || origins
                    .iter()
                    .zip(&expected_origins)
                    .any(|(actual, expected)| {
                        !matches!(expected, BoundaryOrigin::Unknown) && actual != expected
                    }))
        {
            return failed(if web {
                "a web boundary call marshals another source byte"
            } else {
                "a C boundary call marshals another source byte"
            });
        }
        self.check_boundary_origins(
            code,
            origins,
            "a boundary call passes direct arguments in another order",
            web,
        )?;
        self.check_boundary_result(code, target, &flow, result, web)?;
        if !web {
            self.check_c_byval(code)?;
        } else {
            let expected_arguments = types.iter().try_fold(0usize, |count, ty| -> Step<usize> {
                let name = self.types.name(*ty);
                if name.starts_with("core::slice::") || name == "core::str::RefStr" {
                    Ok(count + 2)
                } else {
                    Ok(count + self.form(*ty)?.registers().map_or(1, |it| it.len()))
                }
            })?;
            let result_at = usize::from(origins.len() == expected_arguments + 1);
            self.check_web_arguments(code, types, result, origins, pointers, result_at)?;
        }
        Ok(())
    }

    fn check_boundary_result(
        &mut self,
        code: &Function,
        target: &Function,
        flow: &BoundaryFlow,
        result: Id,
        web: bool,
    ) -> Step<()> {
        let boundary_result = flow
            .returns
            .last()
            .cloned()
            .ok_or_else(|| Stop::Failed("a boundary shell has no return".into()))?;
        let boundary_result = if web && matches!(boundary_result, BoundaryOrigin::Unknown) {
            result_memory(flow)
        } else {
            boundary_result
        };
        let is_unit = self.types.get(result) == &Type::Unit;
        let target_memory = !is_unit && self.form(result)?.registers().is_none();
        if target_memory {
            let Some((_, _, _, pointers)) = flow.calls.first() else {
                return failed("an indirect boundary result has no fastcc call");
            };
            let c_sret = code.parameters.first().is_some_and(|parameter| {
                parameter
                    .attributes
                    .iter()
                    .any(|attribute| matches!(attribute, llvm::Attribute::SRet(_)))
            });
            let right_pointer = if web || c_sret {
                matches!(pointers.first(), Some(BoundaryPointer::Result(0)))
            } else {
                matches!(
                    pointers.first(),
                    Some(BoundaryPointer::Result(_)) | Some(BoundaryPointer::Stack(_, _))
                )
            };
            if !right_pointer {
                return failed(if web {
                    "a web indirect result loses its output buffer"
                } else {
                    "a C indirect result loses its sret buffer"
                });
            }
        }
        if is_unit && target.result == Type_::Void {
            return Ok(());
        }
        let right = (target_memory
            && target.result == Type_::Void
            && matches!(&boundary_result, BoundaryOrigin::Unknown))
            || (web
                && target_memory
                && target.result == Type_::Void
                && matches!(&boundary_result, BoundaryOrigin::Aggregate(_)))
            || (!web
                && target_memory
                && target.result == Type_::Void
                && code.parameters.first().is_some_and(|parameter| {
                    parameter
                        .attributes
                        .iter()
                        .any(|attribute| matches!(attribute, llvm::Attribute::SRet(_)))
                })
                && matches!(&boundary_result, BoundaryOrigin::Aggregate(_)))
            || (!web
                && target.result == Type_::Void
                && target_memory
                && matches!(
                    flow.calls
                        .first()
                        .and_then(|(_, _, _, pointers)| pointers.first()),
                    Some(BoundaryPointer::Stack(_, _))
                )
                && matches!(&boundary_result, BoundaryOrigin::Aggregate(_)))
            || match &boundary_result {
                BoundaryOrigin::CallWhole => true,
                BoundaryOrigin::Aggregate(parts) => parts.iter().enumerate().all(
                    |(index, own)| matches!(own, BoundaryOrigin::CallPart(at) if *at == index),
                ),
                _ => false,
            };
        if !right {
            return failed(if web {
                "a web export returns bytes other than the fastcc result"
            } else {
                "a C export returns bytes other than the fastcc result"
            });
        }
        if !code
            .blocks
            .iter()
            .flatten()
            .any(|it| matches!(it.does, Instruction::Return(_)))
        {
            return failed("a boundary shell has no return");
        }
        Ok(())
    }

    fn check_c_byval(&mut self, code: &Function) -> Step<()> {
        let flow = self.boundary_flow(code);
        for parameter in &code.parameters {
            if parameter.ty != Type_::Pointer
                || parameter
                    .attributes
                    .iter()
                    .any(|it| matches!(it, llvm::Attribute::ByVal(_)))
            {
                continue;
            }
            let dereferenced = code.blocks.iter().flatten().any(|line| match &line.does {
                Instruction::Step(_, Llvm::Register(base), (_, Llvm::Number(_)))
                    if *base == parameter.register =>
                {
                    true
                }
                Instruction::Load {
                    from: Llvm::Register(base),
                    ..
                } if *base == parameter.register => true,
                _ => false,
            });
            if !dereferenced {
                continue;
            }
            let used = flow.calls.iter().any(|(_, _, origins, _)| {
                origins.iter().any(|it| {
                    matches!(it, BoundaryOrigin::Parameter(register, _) if *register == parameter.register)
                })
            });
            if used {
                return failed("a C aggregate argument is missing byval");
            }
        }
        Ok(())
    }

    /// Direct incoming registers are not a useful ordering signal after the
    /// shell has unpacked an aggregate.  Check the independent source origins
    /// instead.  A source parameter may occur more than once only when it is
    /// an explicitly copied C aggregate, and its fields must be consumed in
    /// increasing order.
    fn check_boundary_origins(
        &self,
        code: &Function,
        origins: &[BoundaryOrigin],
        why: &str,
        allow_pointer_aggregate: bool,
    ) -> Step<()> {
        let byval = |register| {
            code.parameters.iter().any(|parameter| {
                parameter.register == register
                    && parameter
                        .attributes
                        .iter()
                        .any(|it| matches!(it, llvm::Attribute::ByVal(_)))
            })
        };
        let mut seen: HashMap<usize, u64> = HashMap::new();
        for origin in origins {
            let BoundaryOrigin::Parameter(parameter, offset) = origin else {
                continue;
            };
            if let Some(previous_offset) = seen.insert(*parameter, *offset)
                && ((!byval(*parameter) && !allow_pointer_aggregate) || *offset <= previous_offset)
            {
                return failed(why);
            }
        }
        Ok(())
    }

    fn expected_boundary_origins(
        &mut self,
        code: &Function,
        types: &[Id],
        result: Id,
        web: bool,
    ) -> Step<Vec<BoundaryOrigin>> {
        let mut parameters = code.parameters.iter();
        let mut expected = Vec::new();
        let indirect = if web {
            self.form(result)?.registers().is_none()
        } else {
            self.types.get(result) != &Type::Unit
                && self.by_value(result).is_none()
                && self.shape(result)?.size > 16
        };
        let web_result =
            web && self.types.get(result) != &Type::Unit && self.by_value(result).is_none();
        let has_c_sret = !web
            && code.parameters.first().is_some_and(|it| {
                it.attributes
                    .iter()
                    .any(|attribute| matches!(attribute, llvm::Attribute::SRet(_)))
            });
        if web_result || has_c_sret {
            parameters
                .next()
                .ok_or_else(|| Stop::Failed("a boundary result has no output parameter".into()))?;
            if indirect || has_c_sret {
                expected.push(BoundaryOrigin::Result);
            }
        }
        for &ty in types {
            let name = self.types.name(ty);
            let is_slice = name.starts_with("core::slice::") || name == "core::str::RefStr";
            if is_slice {
                let pointer = parameters
                    .next()
                    .ok_or_else(|| Stop::Failed("a boundary slice has no pointer".into()))?;
                let length = parameters
                    .next()
                    .ok_or_else(|| Stop::Failed("a boundary slice has no length".into()))?;
                expected.extend([
                    BoundaryOrigin::Parameter(pointer.register, 0),
                    BoundaryOrigin::Parameter(length.register, 0),
                ]);
                continue;
            }
            if self.by_value(ty).is_some() {
                let parameter = parameters.next().ok_or_else(|| {
                    Stop::Failed(format!(
                        "a boundary value has no parameter for {}",
                        self.types.name(ty)
                    ))
                })?;
                expected.push(BoundaryOrigin::Parameter(parameter.register, 0));
                continue;
            }
            let parameter = parameters
                .next()
                .ok_or_else(|| Stop::Failed("a boundary aggregate has no pointer".into()))?;
            let form = self.form(ty)?;
            if !web
                && !parameter
                    .attributes
                    .iter()
                    .any(|attribute| matches!(attribute, llvm::Attribute::ByVal(_)))
            {
                let count = form.registers().map_or(1, |registers| registers.len());
                for _ in 1..count {
                    parameters.next().ok_or_else(|| {
                        Stop::Failed("a boundary aggregate has too few registers".into())
                    })?;
                }
            }
            match (&form.leaves, &form.words) {
                (Some(leaves), _) => {
                    expected.extend(leaves.iter().map(|_| BoundaryOrigin::Unknown))
                }
                (None, Some(words)) => {
                    expected.extend(words.iter().map(|_| BoundaryOrigin::Unknown))
                }
                _ => expected.push(BoundaryOrigin::Unknown),
            }
        }
        Ok(expected)
    }

    fn check_web_arguments(
        &mut self,
        code: &Function,
        types: &[Id],
        _result: Id,
        origins: &[BoundaryOrigin],
        pointers: &[BoundaryPointer],
        result_at: usize,
    ) -> Step<()> {
        let mut at = result_at;
        for ty in types {
            let name = self.types.name(*ty);
            if name.starts_with("core::slice::") || name == "core::str::RefStr" {
                let [
                    BoundaryOrigin::Parameter(pointer, _),
                    BoundaryOrigin::Parameter(length, _),
                ] = origins
                    .get(at..at + 2)
                    .ok_or_else(|| Stop::Failed("a web slice has no pair".into()))?
                else {
                    return failed("a web slice has another argument pair");
                };
                if !matches!(pointers.get(at), Some(BoundaryPointer::Parameter(_, _)))
                    || code
                        .parameters
                        .iter()
                        .any(|it| it.register == *length && it.ty != Type_::Int(32))
                {
                    return failed("a web slice loses its pointer or length");
                }
                let _ = pointer;
                at += 2;
            } else {
                let count = self.form(*ty)?.registers().map_or(1, |it| it.len());
                let own = origins
                    .get(at..at + count)
                    .ok_or_else(|| Stop::Failed("a web value is missing".into()))?;
                if own.iter().any(|it| matches!(it, BoundaryOrigin::Unknown)) {
                    return failed("a web value loses bytes");
                }
                at += count;
            }
        }
        Ok(())
    }

    /// Checks the byte windows that a C shell uses when it opens an aggregate
    /// passed by copy.  The checker derives field ranges from MIR's type table
    /// and the independent layout calculator, then checks each constant GEP
    /// followed by a load in the shell.  This catches a field or tag read from
    /// a neighbouring aggregate slot, including a wrong `sret` layout.
    fn check_c_marshal(&mut self, code: &Function, types: &[Id]) -> Step<()> {
        let mut pointers: HashMap<usize, (Vec<Id>, u64)> = HashMap::new();
        for parameter in &code.parameters {
            let Some(llvm::Attribute::ByVal(bytes)) = parameter
                .attributes
                .iter()
                .find(|it| matches!(it, llvm::Attribute::ByVal(_)))
            else {
                continue;
            };
            let candidates = types
                .iter()
                .copied()
                .filter(|ty| {
                    self.by_value(*ty).is_none()
                        && self.shape(*ty).is_ok_and(|shape| shape.size == *bytes)
                })
                .collect();
            pointers.insert(parameter.register, (candidates, 0));
        }
        for block in &code.blocks {
            for line in block {
                match &line.does {
                    Instruction::Step(_, Llvm::Register(base), (_, Llvm::Number(offset)))
                        if pointers.contains_key(base) =>
                    {
                        let (types, at) = pointers[base].clone();
                        let Some(result) = line.result else {
                            return failed("a C aggregate GEP has no result");
                        };
                        pointers.insert(result, (types, at.saturating_add(*offset as u64)));
                    }
                    Instruction::Load {
                        ty,
                        from: Llvm::Register(pointer),
                        ..
                    } if pointers.contains_key(pointer) => {
                        let (aggregates, at) = &pointers[pointer];
                        let mut valid = aggregates.is_empty();
                        for aggregate in aggregates {
                            if self.aggregate_window(*aggregate, *at, ty)? {
                                valid = true;
                                break;
                            }
                        }
                        if !valid {
                            return failed("a C aggregate load has another field offset");
                        }
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }

    fn aggregate_window(&mut self, aggregate: Id, at: u64, ty: &Type_) -> Result<bool> {
        let bytes = llvm::stored_bytes(ty, self.llvm.target)?;
        let ranges = self.aggregate_ranges(aggregate, 0, 0)?;
        Ok(ranges.is_empty()
            || ranges
                .iter()
                .any(|(offset, size)| *offset == at && bytes >= *size))
    }

    fn aggregate_ranges(&mut self, id: Id, base: u64, depth: usize) -> Result<Vec<(u64, u64)>> {
        if depth > 16 {
            return Ok(Vec::new());
        }
        let shape = self.shape(id)?;
        let Type::Named(path, arguments) = self.types.get(id).clone() else {
            return Ok(vec![(base, shape.size)]);
        };
        let variants = self.types.variants(&path, &arguments)?;
        let mut ranges = Vec::new();
        if shape.tag.1 > 0 {
            ranges.push((base + shape.tag.0, shape.tag.1));
        }
        for (fields, offsets) in variants.iter().zip(&shape.offsets) {
            for (&field, &offset) in fields.iter().zip(offsets) {
                let nested = match self.types.get(field).clone() {
                    Type::Named(name, arguments) => self
                        .types
                        .variants(&name, &arguments)
                        .is_ok_and(|it| !it.is_empty()),
                    _ => false,
                };
                if nested {
                    ranges.extend(self.aggregate_ranges(field, base + offset, depth + 1)?);
                } else {
                    ranges.push((base + offset, self.shape(field)?.size));
                }
            }
        }
        Ok(ranges)
    }

    fn enum_tags(&mut self, id: Id, depth: usize) -> Result<HashSet<u128>> {
        if depth > 16 {
            return Ok(HashSet::new());
        }
        let mut tags: HashSet<u128> = self.shape(id)?.tags.iter().flatten().copied().collect();
        match self.types.get(id).clone() {
            Type::Named(path, arguments) => {
                for fields in self.types.variants(&path, &arguments)? {
                    for field in fields {
                        tags.extend(self.enum_tags(field, depth + 1)?);
                    }
                }
            }
            Type::Array(element, _) | Type::Simd(element, _) | Type::MaybeUninit(element) => {
                tags.extend(self.enum_tags(element, depth + 1)?);
            }
            _ => {}
        }
        Ok(tags)
    }

    fn check_c_guards(&mut self, code: &Function, types: &[Id]) -> Step<()> {
        let flow = self.boundary_flow(code);
        let Some((call_block, _, call_origins, call_pointers)) = flow.calls.first() else {
            return failed("a C shell has no call for its guard");
        };
        let slice_count = types
            .iter()
            .filter(|ty| {
                let name = self.types.name(**ty);
                name.starts_with("core::slice::RefSlice<")
                    || name.starts_with("core::slice::MutSlice<")
                    || name.starts_with("core::str::RefStr<")
            })
            .count();
        let mut guards = 0;
        for (block, lines) in code.blocks.iter().enumerate() {
            let Some(Instruction::Branch(Llvm::Register(condition), yes, no)) =
                lines.last().map(|it| &it.does)
            else {
                continue;
            };
            let Some(bool) = flow.bools.get(condition) else {
                continue;
            };
            let BoundaryBool::And(left, right) = bool else {
                continue;
            };
            let (pointer, length) = match (&**left, &**right) {
                (BoundaryBool::Null(pointer), BoundaryBool::NonZero(length))
                | (BoundaryBool::NonZero(length), BoundaryBool::Null(pointer)) => {
                    (*pointer, *length)
                }
                _ => continue,
            };
            let yes = *code
                .labels
                .get(yes)
                .ok_or_else(|| Stop::Failed("a C guard names no block".into()))?;
            let no = *code
                .labels
                .get(no)
                .ok_or_else(|| Stop::Failed("a C guard names no block".into()))?;
            let yes_abort = self.reaches_abort(code, yes);
            let no_abort = self.reaches_abort(code, no);
            if !yes_abort || no_abort {
                return failed("a C slice guard has its abort branch reversed");
            }
            let (abort, good) = (yes, no);
            if self.reaches(code, abort, *call_block)
                || !self.reaches(code, good, *call_block)
                || !self.dominates(code, block, *call_block)
            {
                return failed("a C slice guard does not dominate its fastcc call");
            }
            let pointer_is_substituted = call_origins
                .iter()
                .zip(call_pointers)
                .any(|(origin, pointer_value)| {
                    matches!(origin, BoundaryOrigin::Parameter(parameter, _) if *parameter == pointer)
                        && matches!(pointer_value, BoundaryPointer::Substituted(parameter, _, _) if *parameter == pointer)
                });
            if pointer_is_substituted {
                guards += 1;
            } else {
                return failed("a C slice lacks its null alignment substitution");
            }
            if !call_origins.iter().any(|origin| {
                matches!(origin, BoundaryOrigin::Parameter(parameter, _) if *parameter == length)
            }) {
                return failed("a C slice guard does not use its length");
            }
        }
        if guards < slice_count {
            return failed("a C slice is missing its null and nonzero-length guard");
        }
        let mut valid_tags = HashSet::new();
        for ty in types {
            valid_tags.extend(self.enum_tags(*ty, 0)?);
        }
        for (origin, cases) in &flow.switches {
            if !cases.iter().all(|tag| valid_tags.contains(tag)) {
                return failed("a C enum check accepts an invalid tag");
            }
            if !matches!(origin, BoundaryOrigin::Parameter(_, _)) {
                return failed("a C enum check does not read its parameter");
            }
        }
        for (block, lines) in code.blocks.iter().enumerate() {
            let Some(Instruction::Switch(_, other, _)) = lines.last().map(|it| &it.does) else {
                continue;
            };
            let other = *code
                .labels
                .get(other)
                .ok_or_else(|| Stop::Failed("a C enum check names no block".into()))?;
            if !self.reaches_abort(code, other) || self.reaches(code, other, *call_block) {
                return failed("a C enum check has no aborting default path");
            }
            if !self.dominates(code, block, *call_block) {
                return failed("a C enum check does not dominate its fastcc call");
            }
        }
        Ok(())
    }

    fn successors(&self, code: &Function, block: usize) -> Vec<usize> {
        let Some(line) = code.blocks.get(block).and_then(|it| it.last()) else {
            return Vec::new();
        };
        let labels = |all: &[String]| {
            all.iter()
                .filter_map(|it| code.labels.get(it).copied())
                .collect()
        };
        match &line.does {
            Instruction::Jump(label) => labels(std::slice::from_ref(label)),
            Instruction::Branch(_, yes, no) => labels(&[yes.clone(), no.clone()]),
            Instruction::Switch(_, other, cases) => {
                let mut all = vec![other.clone()];
                all.extend(cases.iter().map(|it| it.1.clone()));
                labels(&all)
            }
            _ => Vec::new(),
        }
    }

    fn reaches(&self, code: &Function, from: usize, to: usize) -> bool {
        let mut open = vec![from];
        let mut seen = HashSet::new();
        while let Some(block) = open.pop() {
            if block == to {
                return true;
            }
            if !seen.insert(block) {
                continue;
            }
            open.extend(self.successors(code, block));
        }
        false
    }

    fn reaches_abort(&self, code: &Function, from: usize) -> bool {
        let mut open = vec![from];
        let mut seen = HashSet::new();
        while let Some(block) = open.pop() {
            if !seen.insert(block) {
                continue;
            }
            if code.blocks[block].iter().any(|line| {
                matches!(&line.does, Instruction::Call { callee: Llvm::Global(name, 0), .. } if name == "mir2llvm_abort")
            }) {
                return true;
            }
            open.extend(self.successors(code, block));
        }
        false
    }

    fn dominates(&self, code: &Function, dominator: usize, target: usize) -> bool {
        if dominator == 0 {
            return true;
        }
        let mut open = vec![0];
        let mut seen = HashSet::new();
        while let Some(block) = open.pop() {
            if block == dominator || !seen.insert(block) {
                continue;
            }
            if block == target {
                return false;
            }
            open.extend(self.successors(code, block));
        }
        true
    }

    fn check_c_result(&self, code: &Function, target: &Function, result: Id) -> Step<()> {
        let plain = self.by_value(result).map(|it| it.0.clone());
        if let Some(plain) = plain {
            if code.result != plain {
                return failed("a C export has another scalar result");
            }
        } else if code.result != Type_::Void && code.result != target.result {
            return failed("a C aggregate export has another result");
        }
        if target.result == Type_::Void
            && code
                .blocks
                .iter()
                .flat_map(|it| it.iter())
                .any(|it| matches!(it.does, Instruction::Return(Some(_))))
        {
            return failed("a C void result returns a value");
        }
        Ok(())
    }

    fn reports(&mut self, all: &mut Vec<Report>, name: String, path: String, outcome: Step<()>) {
        let here = std::mem::take(&mut self.here);
        let place = here.place(here.at);
        let outcome = match outcome {
            Ok(()) => Outcome::Checked,
            Err(Stop::Refused(why) | Stop::Later(why)) => Outcome::Refused(why, place),
            Err(Stop::Failed(why)) => Outcome::Failed(why, place),
            Err(Stop::Dead) => Outcome::Failed("MIR never gets to its start".into(), place),
        };
        all.push(Report {
            name,
            path,
            outcome,
            obligations: std::mem::take(&mut self.obligations),
        });
    }

    fn code(&self, name: &str) -> Step<&'p Function> {
        let module = self.llvm;
        let index = module.names.get(name);
        let index =
            index.ok_or_else(|| Stop::Failed(format!("LLVM's module has no function {name}")))?;
        let code = &module.functions[*index];
        for it in &code.parameters {
            // Only C's callers extend a number, and nothing reads the bits above.
            if code.is_fast && it.extension.is_some() {
                return Err("a parameter that is extended".into());
            }
            if code.is_fast && !it.attributes.is_empty() {
                return Err("a fastcc parameter has a C ABI attribute".into());
            }
        }
        Ok(code)
    }

    fn internal(&self, name: &str) -> Step<&'p Function> {
        let code = self.code(name)?;
        match code.is_fast && code.is_internal && code.extension.is_none() {
            true => Ok(code),
            false => failed(format!("{name} has another calling convention")),
        }
    }

    fn item(&mut self, symbol: &Symbol, name: &str) -> Step<()> {
        match symbol {
            Symbol::Function(path, arguments) => {
                let code = self.internal(name)?;
                if let Some(operation) = path.strip_prefix(HEAP) {
                    return self.allocator(code, operation, path, arguments);
                }
                if path == HAS_KEPT {
                    return is_no(code);
                }
                let external = code
                    .blocks
                    .iter()
                    .flatten()
                    .find_map(|line| match &line.does {
                        Instruction::Call {
                            is_fast: false,
                            callee: Llvm::Global(name, 0),
                            ..
                        } if self.declaration(name).is_some() && !self.is_runtime(name) => self
                            .c_imports
                            .iter()
                            .find(|(_, expected)| expected.as_str() == name)
                            .map(|(path, expected)| (path.as_str(), expected.as_str())),
                        _ => None,
                    });
                if let Some((_, expected)) = external {
                    self.import(code, expected)?;
                    return self.bind(symbol, name);
                }
                if code.blocks.iter().flatten().any(|line| {
                    matches!(
                        &line.does,
                        Instruction::Call {
                            is_fast: false,
                            callee: Llvm::Global(name, 0),
                            ..
                        } if self.declaration(name).is_some() && !self.is_runtime(name)
                    )
                }) {
                    return failed("an ordinary MIR function calls an external C symbol");
                }
                lockstep::check(self, code, path, arguments)
            }
            Symbol::Dispatch(trait_name, part, purpose) => {
                let code = self.internal(name)?;
                self.dispatch(code, trait_name, *part, purpose)
            }
            Symbol::Static(path) => self.statics(path, name),
            Symbol::ThreadLocal(path) => self.thread_local(path, name),
            Symbol::Table(witness) => self.table(*witness, name),
            Symbol::Named(_) => Err("a name without an item".into()),
        }
    }

    // ---- Tables

    fn global(&self, name: &str) -> Step<&'p llvm::Global> {
        let module = self.llvm;
        let it = module.globals.get(name);
        it.ok_or_else(|| Stop::Failed(format!("LLVM's module has no global {name}")))
    }

    fn table(&mut self, witness: Id, name: &str) -> Step<()> {
        let global = self.global(name)?;
        let ty = self.types.part(witness, 0, 0)?;
        let shape = self.shape(ty)?;
        let number = self
            .tables
            .iter()
            .find(|it| *it.1 == witness)
            .map(|it| *it.0);
        let target = self.llvm.target;
        let word = target.pointer_bits();
        let expected = [
            Initial::Number(32, number.ok_or("a table without a number")?),
            Initial::Number(word, shape.size.into()),
            Initial::Number(word, shape.align.into()),
        ];
        match global.initial == expected
            && global.is_padded
            && global.align % target.pointer_bytes() == 0
            && global.is_constant
            && !global.is_thread_local
        {
            true => Ok(()),
            false => failed(format!("{name} isn't what its type needs")),
        }
    }

    /// Whether each place that opens a table has a case for all that can be there.
    fn all_tables(&mut self) -> Step<()> {
        let tables: Vec<(u128, Id)> = self.tables.iter().map(|it| (*it.0, *it.1)).collect();
        if self.compares_tables {
            // `is_same` compares their numbers, and Rattle takes some types for one.
            let mut seen = HashSet::new();
            for (_, witness) in &tables {
                if !seen.insert(self.types.in_rattle(*witness)) {
                    return failed("two tables are for one type, and something compares them");
                }
            }
        }
        for it in std::mem::take(&mut self.opened) {
            for &(number, table) in &tables {
                if it.numbers.contains(&number) {
                    continue;
                }
                let witness = match it.part {
                    None => table,
                    Some(index) => match self.types.part(table, index, 0) {
                        Ok(it) if matches!(self.types.get(it), Type::Witness(..)) => it,
                        _ => continue,
                    },
                };
                if self.types.trait_of(witness)? != it.trait_name {
                    continue;
                }
                let gets_there = match &it.way {
                    Way::Opened(body, outside) => {
                        let mut environment = outside.clone();
                        environment.push(Ok(witness));
                        self.types.add_terms(&body.terms, &mut environment, 0);
                        let mut seen = HashSet::new();
                        arms::fits(&mut self.types, &mut seen, &body.body, &environment)
                    }
                    // A call with types that Rattle tells apart would be undefined.
                    Way::Dispatch(Purpose::Call(index, more, types, result)) => {
                        let (path, arguments) =
                            self.types.method(witness, &it.trait_name, *index, more)?;
                        let (own, own_result) = self.types_of(&path, &arguments)?;
                        let mut pairs = own.iter().copied().zip(types.iter().copied());
                        own.len() == types.len()
                            && self.are_same_in_rattle(own_result, *result)
                            && pairs.all(|(a, b)| self.are_same_in_rattle(a, b))
                    }
                    Way::Dispatch(_) => true,
                };
                if !gets_there {
                    continue;
                }
                return failed(format!(
                    "a `dyn` of {} has no case for the table {number}",
                    it.trait_name
                ));
            }
        }
        Ok(())
    }

    /// A function that picks another by its first argument, a table.
    fn dispatch(
        &mut self,
        code: &'p Function,
        trait_name: &str,
        part: Option<usize>,
        purpose: &Purpose,
    ) -> Step<()> {
        let (types, result) = match purpose {
            Purpose::Call(_, _, types, result) => (types.clone(), *result),
            Purpose::Pointer(..) => (Vec::new(), self.types.intern(Type::RawPointer)),
            Purpose::Constant(_, ty) => (Vec::new(), *ty),
        };
        let mut numbers = Vec::new();
        for is_learning in [true, false] {
            numbers.clear();
            let mut walk = Walk::new(
                self,
                code,
                Vec::new(),
                Ty::Unit,
                is_learning,
                Notes::default(),
            )?;
            let mut state = walk.start();
            let table = walk.m.terms.any_word();
            let first = code
                .parameters
                .first()
                .filter(|it| it.ty == Type_::Pointer && !it.noalias);
            let first = first.ok_or_else(|| Stop::Failed("no parameter for a table".into()))?;
            walk.registers[first.register] = Some(Reg::Term(table));
            let mut values = Vec::new();
            for &ty in &types {
                values.push((walk.any_value(&mut state, ty, "an argument".into())?, ty));
            }
            walk.passes(&mut state, &values, result, 1)?;
            let number = walk.table_field(&mut state, table, 0, 4)?;
            let line = walk.next(&mut state)?;
            let Instruction::Switch((ty, own), other, cases) = &line.does else {
                return failed("a function for a `dyn` has no switch");
            };
            let own = walk.number(&mut state, ty, own)?;
            walk.same(&state, number, own, &|| {
                "a switch is on another number than a table's".into()
            })?;
            walk.is_abort(&state, other)?;
            for (key, to) in cases {
                let witness = walk.witness_of(*key, trait_name, part)?;
                numbers.push(*key);
                let mut state = state.clone();
                walk.goes_to(&mut state, to)?;
                let bytes = match purpose {
                    Purpose::Constant(index, ty) => {
                        let it = walk.read_constant(&mut state, witness, trait_name, *index)?;
                        walk.encode(*ty, &it)?
                    }
                    Purpose::Pointer(index, more) => {
                        let (path, all) = walk.m.types.method(witness, trait_name, *index, more)?;
                        let symbol = Symbol::Function(path, all);
                        walk.m.points_to(&symbol);
                        let it = walk.symbol(symbol);
                        Rope::term(&walk.m.terms, it)
                    }
                    Purpose::Call(index, more, ..) => {
                        let (path, all) = walk.m.types.method(witness, trait_name, *index, more)?;
                        walk.passes_on(&mut state, Symbol::Function(path, all), &values, result)?;
                        continue;
                    }
                };
                walk.returns(&mut state, &bytes, result)?;
            }
        }
        self.opens(Table {
            trait_name: trait_name.into(),
            part,
            numbers,
            way: Way::Dispatch(purpose.clone()),
        });
        Ok(())
    }

    fn types_of(&mut self, path: &str, arguments: &[Id]) -> Result<(Vec<Id>, Id)> {
        let function = self.types.program.functions.get(path);
        let function = function.ok_or_else(|| format!("the function {path} isn't in the input"))?;
        let environment = self.types.instantiate(&function.generics, arguments, 0)?;
        let mut types = Vec::new();
        for &it in &function.locals[..function.parameters] {
            types.push(self.types.resolve(it, &environment)?);
        }
        Ok((types, self.types.resolve(function.result, &environment)?))
    }

    // ---- Statics

    fn statics(&mut self, path: &str, name: &str) -> Step<()> {
        let global = self.global(name)?;
        let item = &self.types.program.statics[path];
        let mut environment = Vec::new();
        self.types.add_terms(&item.terms, &mut environment, 0);
        let (_, shape) = self.static_type(path)?;
        if global.is_constant || global.is_thread_local || global.align % shape.align != 0 {
            return failed(format!("{name} is another kind of static"));
        }
        let mut image = Image {
            // Those of no part of the value may be anything.
            bytes: vec![None; shape.size as usize],
            symbols: BTreeMap::new(),
        };
        self.initial(&item.initial, &environment, 0, &mut image)?;
        if global.is_padded {
            return failed(format!("LLVM pads between the parts of {name}"));
        }
        let mut at = 0;
        for it in &global.initial {
            let bytes = match it {
                Initial::Bytes(it) => it.clone(),
                Initial::Zeros(count) => vec![0; *count as usize],
                Initial::Number(bits, it) => it.to_le_bytes()[..*bits as usize / 8].to_vec(),
                Initial::Address(name, offset) => {
                    let (symbol, own) = image.symbols.remove(&at).ok_or_else(|| {
                        Stop::Failed(format!(
                            "LLVM has an address at {at} of {path}, and MIR has none"
                        ))
                    })?;
                    self.bind(&symbol, name)?;
                    if own != *offset {
                        return failed(format!(
                            "an address in {path} is {offset} bytes further on, and not {own}"
                        ));
                    }
                    at += self.llvm.target.pointer_bytes() as usize;
                    continue;
                }
            };
            for (index, byte) in bytes.iter().enumerate() {
                let own = image.bytes.get(at + index).copied();
                if own.is_none_or(|it| it.is_some_and(|it| it != *byte)) {
                    return failed(format!("byte {} of {path} is {byte}", at + index));
                }
            }
            at += bytes.len();
        }
        match at == shape.size as usize && image.symbols.is_empty() {
            true => Ok(()),
            false => failed(format!("{path} has another size or more addresses")),
        }
    }

    fn thread_local(&mut self, path: &str, name: &str) -> Step<()> {
        let global = self.global(name)?;
        let item = &self.types.program.thread_locals[path];
        let mut environment = Vec::new();
        self.types.add_terms(&item.terms, &mut environment, 0);
        let ty = self.types.resolve(item.ty, &environment)?;
        let shape = self.shape(ty)?;
        // Each thread's starts as zeros. WebAssembly has one thread here, so its own are the module's.
        let is_same = global.is_thread_local == (self.llvm.target != Target::Wasm32)
            && !global.is_constant
            && global.initial == [Initial::Zeros(shape.size)]
            && global.align % shape.align == 0;
        match is_same {
            true => Ok(()),
            false => failed(format!("{name} is another thread local")),
        }
    }

    /// Writes a constant's bytes into a static's.
    fn initial(
        &mut self,
        constant: &Constant,
        environment: &Environment,
        at: u64,
        image: &mut Image,
    ) -> Step<()> {
        match constant {
            Constant::Scalar(bits, ty) => {
                let ty = self.types.resolve(*ty, environment)?;
                let size = self.shape(ty)?.size;
                match self.scalar(ty) {
                    Some(_) => {
                        let bits = self.narrow(*bits, ty)?;
                        image.put(at, &bits.to_le_bytes()[..size as usize])?;
                    }
                    // A `MaybeUninit` that nobody wrote.
                    None if *bits == 0 => {}
                    None => return Err("a number of another type".into()),
                }
            }
            Constant::Aggregate(ty, variant, fields) => {
                let ty = self.types.resolve(*ty, environment)?;
                let shape = self.shape(ty)?;
                match self.types.get(ty).clone() {
                    Type::Array(element, _) | Type::Simd(element, _) => {
                        let size = self.shape(element)?.size;
                        for (index, it) in fields.iter().enumerate() {
                            self.initial(it, environment, at + index as u64 * size, image)?;
                        }
                    }
                    _ => {
                        let offsets = shape
                            .offsets
                            .get(*variant)
                            .ok_or("a constant of no variant")?;
                        if offsets.len() != fields.len() {
                            return Err("a constant has another number of fields".into());
                        }
                        for (it, offset) in fields.iter().zip(offsets) {
                            self.initial(it, environment, at + offset, image)?;
                        }
                    }
                }
                if let Some(Some(tag)) = shape.tags.get(*variant) {
                    let (offset, size) = shape.tag;
                    image.put(at + offset, &tag.to_le_bytes()[..size as usize])?;
                }
            }
            Constant::Bytes(_, _, bytes) => image.put(at, bytes)?,
            Constant::Repeat(ty, count, element) => {
                let ty = self.types.resolve(*ty, environment)?;
                let Type::Array(own, _) = *self.types.get(ty) else {
                    return Err("a repeated constant isn't an array".into());
                };
                let size = self.shape(own)?.size;
                for index in 0..if size == 0 { 0 } else { *count } {
                    self.initial(element, environment, at + index * size, image)?;
                }
            }
            Constant::Function(path, arguments) => {
                let arguments = pick(environment, arguments)?;
                let symbol = Symbol::Function(path.clone(), arguments);
                self.points_to(&symbol);
                image.points(at, symbol, 0);
            }
            Constant::Table(term) => {
                let witness = lookup(environment, *term)?;
                image.points(at, Symbol::Table(witness), 0);
            }
            // Rattle counted it by its layouts for 64 bits, and a part of a part may lie elsewhere with others.
            Constant::Static(path, offset)
                if *offset != 0 && self.llvm.target.pointer_bits() != 64 =>
            {
                return Err(format!(
                    "an address {offset} bytes into the static {path}, which MIR has only for 64 bits"
                )
                .into());
            }
            Constant::Static(path, offset) => {
                image.points(at, Symbol::Static(path.clone()), *offset as i64);
            }
        }
        Ok(())
    }

    // ---- What C calls

    /// Checks that a function with C's convention passes its arguments to the one that it is for, and gives its result.
    fn export(&mut self, path: &str, name: &str) -> Step<()> {
        let code = self.code(name)?;
        if code.is_fast || code.is_internal {
            return failed("an export has another calling convention");
        }
        let (types, result) = self.types_of(path, &[])?;
        for is_learning in [true, false] {
            let mut walk = Walk::new(
                self,
                code,
                Vec::new(),
                Ty::Unit,
                is_learning,
                Notes::default(),
            )?;
            let mut state = walk.start();
            let has_value = walk.m.by_value(result);
            let is_unit = *walk.m.types.get(result) == Type::Unit;
            let mut parameters = code.parameters.iter();
            let mut next = |ty: &Type_, extension: Option<&str>| match parameters.next() {
                Some(it) if it.ty == *ty && !it.noalias && it.extension.as_deref() == extension => {
                    Ok(it.register)
                }
                _ => failed("a parameter of an export has another type"),
            };
            let expected = match (&has_value, is_unit) {
                (Some((ty, extension)), _) => (ty.clone(), *extension),
                (None, _) => (Type_::Void, None),
            };
            if (code.result.clone(), code.extension.as_deref()) != expected {
                return failed("an export has another result");
            }
            let shape = walk.shape(result)?;
            if has_value.is_none() && !is_unit {
                let register = next(&Type_::Pointer, None)?;
                walk.registers[register] = Some(Reg::Private(Private::At(state.objects.len(), 0)));
                state.objects.push(Object {
                    owner: Owner::Result,
                    size: shape.size,
                    align: shape.align,
                    bytes: Rope::hole(shape.size).into(),
                    bound: None,
                    narrow: None,
                });
            }
            let mut values = Vec::new();
            for &ty in &types {
                if let Some((own, extension)) = walk.m.by_value(ty) {
                    let value = walk.any_value(&mut state, ty, "an argument".into())?;
                    let Value::Scalar(it) = value else {
                        return Err("a number of C's that isn't one".into());
                    };
                    walk.registers[next(&own, extension)?] = Some(Reg::Term(it));
                    values.push((value, ty));
                    continue;
                }
                // C passes the address of any other value.
                let pointer = walk.m.terms.any_word();
                walk.registers[next(&Type_::Pointer, None)?] = Some(Reg::Term(pointer));
                let place = Address {
                    pointer,
                    ty,
                    is_unaligned: false,
                };
                values.push((walk.load(&mut state, &place)?, ty));
            }
            if parameters.next().is_some() {
                return failed("an export has more parameters");
            }
            let symbol = Symbol::Function(path.into(), Vec::new());
            let value = walk.calls(&mut state, Err(symbol), None, &values, result)?;
            let bytes = walk.encode(result, &value)?;
            let line = walk.next(&mut state)?;
            match (&line.does, has_value) {
                (Instruction::Return(Some((ty, own))), Some((expected, _))) if *ty == expected => {
                    let it = walk.operand(&state, ty, own)?;
                    let Value::Scalar(value) = value else {
                        return Err("a number of C's that isn't one".into());
                    };
                    let Reg::Term(it) = it else {
                        return failed("an export gives no number");
                    };
                    walk.same(&state, value, it, &|| "an export's result".into())?;
                }
                (Instruction::Return(None), None) => {
                    if !is_unit {
                        let own = state.objects[0].bytes.clone();
                        walk.same_bytes(&state, &bytes, &own, &|| "an export's result".into())?;
                    }
                }
                _ => return failed("an export returns in another way"),
            }
        }
        Ok(())
    }

    /// The bits of a constant of a scalar type at its own width. MIR has a `usize` and an `isize` with 64, whatever the target has, and one
    /// that this target's can't be is refused.
    pub fn narrow(&self, bits: u128, ty: Id) -> Result<u128> {
        let wrong = || format!("{bits} isn't a {} here", self.types.name(ty));
        let scalar = self.scalar(ty).ok_or_else(wrong)?;
        let width = scalar.width();
        let written = match self.types.get(ty) {
            Type::Usize | Type::Isize => 64,
            _ => width,
        };
        let low = bits & mask(width);
        let back = match scalar.is_signed() {
            true => signed(low, width) as u128 & mask(written),
            false => low,
        };
        (back == bits).then_some(low).ok_or_else(wrong)
    }

    /// The register for a type that C passes by value, and how its caller extends it.
    ///
    /// Linux on AArch64 leaves the high bits of a narrow argument or result unspecified.
    fn by_value(&self, ty: Id) -> Option<(Type_, Option<&'static str>)> {
        let scalar = self.scalar(ty).filter(|it| it.bytes <= 8)?;
        let is_narrow = self.llvm.target != Target::Arm64 && scalar.bytes < 4 && !scalar.is_float();
        let extension = match (is_narrow, scalar.is_signed()) {
            (false, _) => None,
            (true, true) => Some("signext"),
            (true, false) => Some("zeroext"),
        };
        Some((scalar.register(), extension))
    }

    // ---- The allocator

    /// Rattle's own heap has no translation. The runtime takes its place, by this contract:
    ///
    /// - no bytes are a block at the address of the alignment, and freeing it does nothing;
    /// - anything else goes to the runtime with the same numbers, and a null pointer is an error.
    fn allocator(
        &mut self,
        code: &'p Function,
        operation: &str,
        path: &str,
        arguments: &[Id],
    ) -> Step<()> {
        let (types, result) = self.types_of(path, arguments)?;
        let call = match (operation, types.len()) {
            ("allocate", 3) => "mir2llvm_allocate",
            ("allocate_zeroed", 3) => "mir2llvm_allocate_zeroed",
            ("reallocate", 5) => "mir2llvm_reallocate",
            ("deallocate", 4) => "mir2llvm_deallocate",
            _ => return Err(format!("the allocator's `{operation}`").into()),
        };
        let mut walk = Walk::new(self, code, Vec::new(), Ty::Unit, false, Notes::default())?;
        let mut state = walk.start();
        let mut values = Vec::new();
        for &ty in &types {
            let value = walk.any_value(&mut state, ty, "an argument".into())?;
            if let Value::Scalar(it) = value {
                walk.mark(&mut state, it);
            }
            values.push((value, ty));
        }
        walk.passes(&mut state, &values, result, 0)?;
        let mut words = Vec::new();
        for (it, _) in &values[1..] {
            let Value::Scalar(it) = it else {
                return Err("the allocator takes more than numbers".into());
            };
            words.push(*it);
        }
        let mut ends = Vec::new();
        walk.explores(state, None, None, &mut ends)?;
        for end in &mut ends {
            let state = &mut end.state;
            walk.registers = std::mem::take(&mut end.registers);
            let zero = walk.m.terms.zero();
            // The first is the pointer of the two that take one.
            let size = words[usize::from(types.len() > 3)];
            let is_empty = walk.m.terms.equal(size, zero);
            let gives = |walk: &mut Walk, state: &mut State, at: Option<T>| -> Step<Rope> {
                let field = match at {
                    Some(it) => Rope::term(&walk.m.terms, it),
                    None => Rope::new(),
                };
                let variant = usize::from(at.is_none());
                let it = walk.construct(state, result, variant, &[field])?;
                walk.encode(result, &it)
            };
            let Some((name, given, block)) = &end.call else {
                if operation == "reallocate" {
                    return failed("a block that isn't moved");
                }
                walk.must(state, is_empty, &|| {
                    "only a block without bytes needs no call".into()
                });
                let bytes = match operation {
                    "deallocate" => Rope::new(),
                    _ => gives(&mut walk, state, Some(words[1]))?,
                };
                walk.returns(state, &bytes, result)?;
                continue;
            };
            if name != call || given.len() != words.len() {
                return failed(format!("the allocator's `{operation}` calls {name}"));
            }
            for (own, it) in words.iter().zip(given) {
                walk.same(state, *own, *it, &|| format!("an argument of {name}"))?;
            }
            if operation != "reallocate" {
                let has_bytes = walk.m.terms.not(is_empty);
                walk.must(state, has_bytes, &|| {
                    "a block without bytes needs no call".into()
                });
            }
            let Some(block) = *block else {
                walk.returns(state, &Rope::new(), result)?;
                continue;
            };
            // Each way knows whether it is null.
            let is_null = walk.m.terms.equal(block, zero);
            let is_known = state.known.contains(&is_null);
            if !is_known {
                let is_some = walk.m.terms.not(is_null);
                walk.must(state, is_some, &|| "a null pointer is an error".into());
            }
            let bytes = gives(&mut walk, state, (!is_known).then_some(block))?;
            walk.returns(state, &bytes, result)?;
        }
        Ok(())
    }
}

/// A way through one of the allocator's functions, up to its return.
pub struct End {
    state: State,
    registers: Vec<Option<Reg>>,
    /// The runtime's function, its arguments and its result.
    call: Option<(String, Vec<T>, Option<T>)>,
}

impl Walk<'_, '_> {
    /// Goes each way by itself up to where it returns.
    fn explores(
        &mut self,
        state: State,
        from: Option<usize>,
        call: Option<(String, Vec<T>, Option<T>)>,
        ends: &mut Vec<End>,
    ) -> Step<()> {
        let (mut state, mut call, mut from) = (state, call, from);
        if ends.len() > 8 {
            return Err("the allocator has more ways than it needs".into());
        }
        loop {
            // These depend on the block before.
            while let Instruction::Phi(ty, ways) = &self.line(&state)?.does {
                let line = self.line(&state)?;
                let is_it = |it: &&(Llvm, String)| self.code.labels.get(&it.1).copied() == from;
                let way = ways
                    .iter()
                    .find(is_it)
                    .ok_or("a `phi` without this block")?;
                let it = self.operand(&state, ty, &way.0)?;
                self.registers[line.result.ok_or("a `phi` without a register")?] = Some(it);
                state.at.1 += 1;
            }
            let line = self.next(&mut state)?;
            // Each way ends, as none goes back.
            let goes_on = |walk: &mut Self, state: &mut State, to: &str| {
                let before = state.at.0;
                walk.goes_to(state, to)?;
                match state.at.0 > before {
                    true => Ok(()),
                    false => Err(Stop::from("a jump back in the allocator")),
                }
            };
            match &line.does {
                Instruction::Return(_) => {
                    let registers = self.registers.clone();
                    ends.push(End {
                        state,
                        registers,
                        call,
                    });
                    return Ok(());
                }
                Instruction::Jump(to) => {
                    from = Some(state.at.0);
                    goes_on(self, &mut state, to)?;
                }
                Instruction::Branch(condition, yes, no) => {
                    let condition = self.number(&mut state, &Type_::Int(1), condition)?;
                    let opposite = self.m.terms.not(condition);
                    let before = Some(state.at.0);
                    for (to, fact) in [(yes, condition), (no, opposite)] {
                        let mut way = state.clone();
                        match self.given(&mut way, fact) {
                            Err(Stop::Dead) => continue,
                            it => it?,
                        }
                        goes_on(self, &mut way, to)?;
                        self.explores(way, before, call.clone(), ends)?;
                    }
                    return Ok(());
                }
                Instruction::Call {
                    callee: Llvm::Global(name, 0),
                    arguments,
                    is_fast: false,
                    ..
                } if call.is_none() => {
                    let mut given = Vec::new();
                    for it in arguments {
                        given.push(self.number(&mut state, &it.value.0, &it.value.1)?);
                    }
                    let mut result = None;
                    if let Some(index) = line.result {
                        let it = self.m.terms.any_word();
                        self.registers[index] = Some(Reg::Term(it));
                        result = Some(it);
                    }
                    call = Some((name.clone(), given, result));
                    state.at.1 += 1;
                }
                _ => return failed(format!("the allocator does `{}`", line.text)),
            }
        }
    }

    /// A function for a `dyn` calls the one that it found with its own arguments, and gives what that gives.
    fn passes_on(
        &mut self,
        state: &mut State,
        symbol: Symbol,
        values: &[(Value, Id)],
        result: Id,
    ) -> Step<()> {
        // Its result goes right to where the caller wants it, which is memory that nothing here reads.
        let value = self.calls(state, Err(symbol), None, values, result)?;
        let bytes = self.encode(result, &value)?;
        self.returns(state, &bytes, result)
    }
}

/// Its contract allows any answer.
fn is_no(code: &Function) -> Step<()> {
    let [block] = &code.blocks[..] else {
        return failed("a hint that does something");
    };
    match &block[..] {
        [only] if only.does == Instruction::Return(Some((Type_::Int(1), Llvm::Number(0)))) => {
            Ok(())
        }
        _ => failed("a hint that does something"),
    }
}

fn shift_origin(origin: &BoundaryOrigin, offset: u64) -> Option<BoundaryOrigin> {
    match origin {
        BoundaryOrigin::Parameter(parameter, at) => Some(BoundaryOrigin::Parameter(
            *parameter,
            at.saturating_add(offset),
        )),
        BoundaryOrigin::Result => Some(BoundaryOrigin::Result),
        _ if offset == 0 => Some(origin.clone()),
        _ => None,
    }
}

fn result_memory(flow: &BoundaryFlow) -> BoundaryOrigin {
    let mut parts: Vec<_> = flow
        .memory
        .iter()
        .filter_map(|(&(root, at), value)| (root == usize::MAX).then_some((at, value.clone())))
        .collect();
    parts.sort_by_key(|it| it.0);
    match parts.as_slice() {
        [] => BoundaryOrigin::Unknown,
        [(0, value)] => value.clone(),
        _ => BoundaryOrigin::Aggregate(parts.into_iter().map(|(_, value)| value).collect()),
    }
}

fn constant_alignment(text: &str) -> u64 {
    text.split("inttoptr (i64 ")
        .nth(1)
        .and_then(|it| it.split_whitespace().next())
        .and_then(|it| it.parse().ok())
        .unwrap_or(0)
}

/// A static's first bytes, where some may be anything, and the addresses in it.
struct Image {
    bytes: Vec<Option<u8>>,
    symbols: BTreeMap<usize, (Symbol, i64)>,
}

impl Image {
    fn put(&mut self, at: u64, bytes: &[u8]) -> Result<()> {
        let start = at as usize;
        let place = self.bytes.get_mut(start..start + bytes.len());
        for (to, it) in place
            .ok_or("a constant doesn't fit in its static")?
            .iter_mut()
            .zip(bytes)
        {
            *to = Some(*it);
        }
        Ok(())
    }

    fn points(&mut self, at: u64, symbol: Symbol, offset: i64) {
        self.symbols.insert(at as usize, (symbol, offset));
    }
}
