// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Builds a program from a list of modules.
//!
//! ```
//! use modules::{Info, Module, Provides, Registry, RegisterError, assemble};
//!
//! // An extension point is a plain type, owned by the crate that defines it.
//! #[derive(Default)]
//! struct EntityTypes(Vec<&'static str>);
//!
//! struct World;
//! impl Module for World {
//!     fn info(&self) -> Info {
//!         Info {
//!             name: "world",
//!             version: env!("CARGO_PKG_VERSION"),
//!             provides: &[Provides::Only("entities")],
//!             needs: &[],
//!         }
//!     }
//!     fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
//!         registry.slot::<EntityTypes>();
//!         Ok(())
//!     }
//! }
//!
//! struct Doors;
//! impl Module for Doors {
//!     fn info(&self) -> Info {
//!         Info {
//!             name: "doors",
//!             version: env!("CARGO_PKG_VERSION"),
//!             provides: &[],
//!             needs: &["entities"],
//!         }
//!     }
//!     fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
//!         registry.slot::<EntityTypes>().0.push("door");
//!         Ok(())
//!     }
//! }
//!
//! const GAME: &[&dyn Module] = &[&Doors, &World];
//! let mut registry = assemble(GAME)?;
//! assert_eq!(registry.take::<EntityTypes>()?.0, ["door"]);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

use std::any::{Any, TypeId, type_name};
use std::collections::HashMap;
use std::fmt;

pub type RegisterError = Box<dyn std::error::Error + Send + Sync>;

pub trait Module {
    fn info(&self) -> Info;

    /// Runs once at startup, after every module that provides something this
    /// one needs.
    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError>;
}

#[derive(Clone, Copy, Debug)]
pub struct Info {
    /// Unique within a program.
    pub name: &'static str,
    pub version: &'static str,
    /// A module that provides something must put it in the registry.
    pub provides: &'static [Provides],
    /// Capabilities that another module in the list must provide. Every provider
    /// registers first, so a module can't need what it provides itself.
    pub needs: &'static [&'static str],
}

/// A capability is a name that modules agree on, such as `"renderer"`.
#[derive(Clone, Copy, Debug)]
pub enum Provides {
    /// A second provider in the same program is an error.
    Only(&'static str),
    /// Other modules may provide it too, and the program chooses among them.
    Choice(&'static str),
}

impl Provides {
    fn capability(self) -> &'static str {
        match self {
            Provides::Only(capability) | Provides::Choice(capability) => capability,
        }
    }
}

/// Holds one value of each type that modules ask for.
#[derive(Default)]
pub struct Registry {
    values: HashMap<TypeId, Box<dyn Any>>,
    /// Whether the module that registers now has registered anything.
    used: bool,
}

/// No module put a value of this type in the registry.
#[derive(Debug)]
pub struct NotRegistered(&'static str);

impl fmt::Display for NotRegistered {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "no module in the list registered a `{}`", self.0)
    }
}

impl std::error::Error for NotRegistered {}

impl Registry {
    /// Registers something that only one module can, such as the physics.
    pub fn provide<T: 'static>(&mut self, value: T) -> Result<(), RegisterError> {
        self.used = true;
        match self.values.insert(TypeId::of::<T>(), Box::new(value)) {
            None => Ok(()),
            Some(_) => Err(format!("there already is a `{}`", type_name::<T>()).into()),
        }
    }

    /// A value that several modules add to, such as a list. The first use
    /// creates it.
    pub fn slot<T: Default + 'static>(&mut self) -> &mut T {
        self.used = true;
        self.values
            .entry(TypeId::of::<T>())
            .or_insert_with(|| Box::new(T::default()))
            .downcast_mut()
            .expect("values are stored under their own type")
    }

    /// Moves a value out, for the program to use.
    pub fn take<T: 'static>(&mut self) -> Result<T, NotRegistered> {
        let value = self.values.remove(&TypeId::of::<T>());
        value
            .and_then(|value| value.downcast().ok())
            .map(|value| *value)
            .ok_or(NotRegistered(type_name::<T>()))
    }
}

#[derive(Debug)]
pub enum AssembleError {
    DuplicateModule(&'static str),
    DuplicateProvider {
        capability: &'static str,
        modules: [&'static str; 2],
    },
    Missing {
        module: &'static str,
        capability: &'static str,
    },
    /// Each module needs the next, and the last needs the first.
    Circular(Vec<&'static str>),
    Register {
        module: &'static str,
        source: RegisterError,
    },
    /// The module says it provides this, but put nothing in the registry.
    NothingRegistered {
        module: &'static str,
        capability: &'static str,
    },
}

impl fmt::Display for AssembleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateModule(name) => {
                write!(f, "two modules are named `{name}`")
            }
            Self::DuplicateProvider {
                capability,
                modules: [a, b],
            } => write!(
                f,
                "modules `{a}` and `{b}` both provide `{capability}`, which allows only one"
            ),
            Self::Missing { module, capability } => write!(
                f,
                "module `{module}` needs `{capability}`, but no module in the list provides it"
            ),
            Self::Circular(names) => {
                write!(f, "modules need each other in a circle: ")?;
                for name in names {
                    write!(f, "`{name}` -> ")?;
                }
                write!(f, "`{}`", names[0])
            }
            Self::Register { module, source } => {
                write!(f, "module `{module}` failed to register: {source}")
            }
            Self::NothingRegistered { module, capability } => write!(
                f,
                "module `{module}` says it provides `{capability}`, but registered nothing"
            ),
        }
    }
}

impl std::error::Error for AssembleError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Register { source, .. } => Some(source.as_ref()),
            _ => None,
        }
    }
}

/// For what refers to modules by name, such as the settings of a project.
pub fn names(modules: &[&dyn Module]) -> Vec<&'static str> {
    modules.iter().map(|module| module.info().name).collect()
}

/// Registers modules in list order, except that what a module needs comes
/// before it. Nothing is registered if the list itself is wrong.
pub fn assemble(modules: &[&dyn Module]) -> Result<Registry, AssembleError> {
    let infos: Vec<Info> = modules.iter().map(|m| m.info()).collect();
    let mut registry = Registry::default();
    for i in registration_order(&infos)? {
        let Info {
            name,
            version,
            provides,
            ..
        } = infos[i];
        registry.used = false;
        measurements::registering(name, || modules[i].register(&mut registry)).map_err(
            |source| AssembleError::Register {
                module: name,
                source,
            },
        )?;
        if !registry.used
            && let Some(claim) = provides.first()
        {
            return Err(AssembleError::NothingRegistered {
                module: name,
                capability: claim.capability(),
            });
        }
        tracing::debug!(module = name, version, "module registered");
    }
    Ok(registry)
}

fn registration_order(infos: &[Info]) -> Result<Vec<usize>, AssembleError> {
    check_duplicates(infos)?;
    let mut order = Vec::new();
    for i in 0..infos.len() {
        visit(i, infos, &mut Vec::new(), &mut order)?;
    }
    Ok(order)
}

fn check_duplicates(infos: &[Info]) -> Result<(), AssembleError> {
    for (i, b) in infos.iter().enumerate() {
        for a in &infos[..i] {
            if a.name == b.name {
                return Err(AssembleError::DuplicateModule(a.name));
            }
            for (&pa, &pb) in a
                .provides
                .iter()
                .flat_map(|pa| b.provides.iter().map(move |pb| (pa, pb)))
            {
                let both_choices = matches!((pa, pb), (Provides::Choice(_), Provides::Choice(_)));
                if pa.capability() == pb.capability() && !both_choices {
                    return Err(AssembleError::DuplicateProvider {
                        capability: pa.capability(),
                        modules: [a.name, b.name],
                    });
                }
            }
        }
    }
    Ok(())
}

/// `path` holds the modules that are waiting for this one.
fn visit(
    i: usize,
    infos: &[Info],
    path: &mut Vec<usize>,
    order: &mut Vec<usize>,
) -> Result<(), AssembleError> {
    if order.contains(&i) {
        return Ok(());
    }
    if let Some(start) = path.iter().position(|&p| p == i) {
        let names = path[start..].iter().map(|&p| infos[p].name).collect();
        return Err(AssembleError::Circular(names));
    }
    path.push(i);
    for &capability in infos[i].needs {
        let mut found = false;
        for (provider, info) in infos.iter().enumerate() {
            if info.provides.iter().any(|p| p.capability() == capability) {
                found = true;
                visit(provider, infos, path, order)?;
            }
        }
        if !found {
            return Err(AssembleError::Missing {
                module: infos[i].name,
                capability,
            });
        }
    }
    path.pop();
    order.push(i);
    Ok(())
}
