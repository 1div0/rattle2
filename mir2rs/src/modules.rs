//! Which module of the library each of its items is in. That of a single crate has only its root.

use crate::emit::Emitter;
use crate::surface::{Callback, Surface};
use std::collections::BTreeMap;
use std::fmt::Write;

type Result<T> = std::result::Result<T, String>;

pub use rattle_lower::library::Module;
use rattle_lower::library::crate_of;

pub struct Modules<'t> {
    pub all: &'t [Module],
    /// The one that the emitter writes in.
    pub at: usize,
    pub texts: Vec<String>,
    /// Rust's closures, with the module of each. It has a function that calls the closure, once MIR does.
    pub externals: Vec<(usize, Callback)>,
    pub callers: BTreeMap<usize, String>,
}

impl<'t> Modules<'t> {
    pub fn new(all: &'t [Module]) -> Self {
        Modules {
            all,
            at: 0,
            texts: vec![String::new(); all.len()],
            externals: Vec::new(),
            callers: BTreeMap::new(),
        }
    }

    /// Whether a crate is the one that the emitter writes, or another of the library's.
    pub fn is_own(&self, name: &str) -> bool {
        self.all.iter().any(|it| it.of == name)
    }

    /// The visibility of what only other modules of the library need.
    pub fn inside(&self) -> &'static str {
        match self.all {
            [Module { name: None, .. }] => "",
            _ => "pub(crate) ",
        }
    }

    /// What says in an error which module it is about.
    pub fn of(&self, module: usize) -> String {
        let name = self.all.get(module).and_then(|it| it.name.as_ref());
        name.map_or(String::new(), |it| format!(" of the module `{it}`"))
    }

    /// The Rust path of a module.
    pub fn path(&self, module: usize) -> String {
        let name = self.all.get(module).and_then(|it| it.name.as_ref());
        name.map_or("crate::api".into(), |it| format!("crate::api::{it}"))
    }

    /// The module of the crate that declares the item at this path, if the library lists it.
    pub fn home(&self, path: &str) -> Option<usize> {
        self.all.iter().position(|it| it.of == crate_of(path))
    }

    fn name_of(&self, module: usize) -> &str {
        let name = self.all.get(module).and_then(|it| it.name.as_deref());
        name.unwrap_or("the crate")
    }

    /// What the module that the emitter writes in calls a type.
    pub fn named(&self, name: &str, path: &str) -> String {
        match self.home(path).filter(|it| *it != self.at) {
            Some(home) => format!("super::{}::{name}", self.name_of(home)),
            None => name.to_string(),
        }
    }

    pub fn rust(&self, surface: &Surface) -> String {
        surface.rust_with(&|name, path| self.named(name, path))
    }

    /// The Rust type of a pointer to a closure.
    pub fn callback(&self, callback: &Callback) -> String {
        callback.rust_with(&|name, path| self.named(name, path))
    }

    pub fn index(&self, module: &Option<String>) -> Result<usize> {
        self.all
            .iter()
            .position(|it| it.name == *module)
            .ok_or_else(|| format!("unknown module {module:?}"))
    }

    /// The number of a closure's type.
    pub fn external(&mut self, callback: &Callback) -> usize {
        let known = self.externals.iter().position(|it| it.1 == *callback);
        known.unwrap_or_else(|| {
            self.externals.push((self.at, callback.clone()));
            self.externals.len() - 1
        })
    }
}

impl Emitter<'_, '_> {
    /// The library's text, once all of its modules are written.
    pub fn modules_text(&mut self) -> String {
        let mut texts = std::mem::take(&mut self.modules.texts);
        for (index, text) in &self.modules.callers {
            texts[self.modules.externals[*index].0] += text;
        }
        let mut library = String::new();
        for (module, text) in self.modules.all.iter().zip(texts) {
            let Some(name) = &module.name else {
                library += &text;
                continue;
            };
            let _ = write!(
                library,
                "/// The crate `{}`.\npub mod {name} {{\nuse crate::mir::{{self, *}};\nuse crate::rt;\n\n{}\n}}\n\n",
                module.of,
                text.trim_end()
            );
        }
        library
    }
}
