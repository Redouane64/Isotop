// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use modules::Provides::{Choice, Only};
use modules::*;

/// Records its name, so tests can see who registered and when.
struct Fake(Info);

#[derive(Default)]
struct Registered(Vec<&'static str>);

impl Module for Fake {
    fn info(&self) -> Info {
        self.0
    }
    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        registry.slot::<Registered>().0.push(self.0.name);
        Ok(())
    }
}

fn fake(name: &'static str, provides: &'static [Provides], needs: &'static [&'static str]) -> Fake {
    Fake(Info {
        name,
        version: "1.0.0",
        provides,
        needs,
    })
}

fn order(modules: &[&dyn Module]) -> Vec<&'static str> {
    let mut registry = assemble(modules).unwrap();
    registry.take::<Registered>().unwrap().0
}

fn error(modules: &[&dyn Module]) -> String {
    assemble(modules).err().unwrap().to_string()
}

#[test]
fn needs_register_first_and_the_rest_keeps_list_order() {
    let gl = fake("gl", &[Choice("renderer")], &["window"]);
    let soft = fake("soft", &[Choice("renderer")], &[]);
    let hud = fake("hud", &[], &["renderer"]);
    let window = fake("window", &[Only("window")], &[]);

    assert_eq!(
        order(&[&hud, &gl, &soft, &window]),
        ["window", "gl", "soft", "hud"]
    );
    assert_eq!(
        order(&[&soft, &gl, &window, &hud]),
        ["soft", "window", "gl", "hud"]
    );
}

#[test]
fn a_module_with_two_dependents_registers_once() {
    let core = fake("core", &[Only("core")], &[]);
    let a = fake("a", &[Only("a")], &["core"]);
    let b = fake("b", &[Only("b")], &["core"]);
    let top = fake("top", &[], &["a", "b"]);
    assert_eq!(order(&[&top, &b, &a, &core]), ["core", "a", "b", "top"]);
}

#[test]
fn an_exclusive_capability_is_replaced_by_changing_the_list() {
    let walking = fake("walking", &[Only("physics")], &[]);
    let ragdolls = fake("ragdolls", &[Only("physics")], &[]);
    let game = fake("game", &[], &["physics"]);
    assert_eq!(order(&[&game, &walking]), ["walking", "game"]);
    assert_eq!(order(&[&game, &ragdolls]), ["ragdolls", "game"]);
    assert_eq!(
        error(&[&game, &walking, &ragdolls]),
        "modules `walking` and `ragdolls` both provide `physics`, which allows only one"
    );
}

#[test]
fn a_choice_cannot_join_an_exclusive_provider() {
    let only = fake("only", &[Only("audio")], &[]);
    let choice = fake("choice", &[Choice("audio")], &[]);
    for list in [[&only as &dyn Module, &choice], [&choice, &only]] {
        assert!(error(&list).contains("both provide `audio`"));
    }
}

#[test]
fn a_repeated_module_is_named() {
    let a = fake("a", &[], &[]);
    assert_eq!(error(&[&a, &a]), "two modules are named `a`");
}

#[test]
fn a_missing_requirement_names_the_module_and_the_need() {
    let door = fake("door", &[], &["entities"]);
    assert_eq!(
        error(&[&door]),
        "module `door` needs `entities`, but no module in the list provides it"
    );
}

#[test]
fn a_circle_lists_only_the_modules_in_it() {
    let outside = fake("outside", &[], &["a"]);
    let a = fake("a", &[Only("a")], &["b"]);
    let b = fake("b", &[Only("b")], &["c"]);
    let c = fake("c", &[Only("c")], &["a"]);
    assert_eq!(
        error(&[&outside, &a, &b, &c]),
        "modules need each other in a circle: `a` -> `b` -> `c` -> `a`"
    );

    let own = fake("own", &[Only("x")], &["x"]);
    assert_eq!(
        error(&[&own]),
        "modules need each other in a circle: `own` -> `own`"
    );
}

/// Does something else than record its name.
struct Custom(Fake, fn(&mut Registry) -> Result<(), RegisterError>);
impl Module for Custom {
    fn info(&self) -> Info {
        self.0.info()
    }
    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        self.1(registry)
    }
}

fn broken() -> Custom {
    Custom(fake("broken", &[], &[]), |_| Err("no sound card".into()))
}

#[test]
fn a_failed_registration_names_the_module() {
    assert_eq!(
        error(&[&broken()]),
        "module `broken` failed to register: no sound card"
    );
}

#[test]
fn a_wrong_list_is_reported_before_anything_registers() {
    // `broken` comes first, so its own error would win if it had been run.
    let door = fake("door", &[], &["entities"]);
    assert!(matches!(
        assemble(&[&broken(), &door]),
        Err(AssembleError::Missing { .. })
    ));
}

#[test]
fn a_module_that_provides_something_must_register_it() {
    let empty = Custom(fake("silent", &[Choice("audio")], &[]), |_| Ok(()));
    // Another module that registers something does not make up for it.
    let other = fake("other", &[Choice("audio")], &[]);
    for list in [[&empty as &dyn Module, &other], [&other, &empty]] {
        assert_eq!(
            error(&list),
            "module `silent` says it provides `audio`, but registered nothing"
        );
    }
    let honest = Custom(fake("passive", &[], &[]), |_| Ok(()));
    assert!(assemble(&[&honest]).is_ok());
}

#[test]
fn a_single_value_can_be_provided_once() {
    let a = Custom(fake("a", &[], &[]), |r| r.provide(1u8));
    let b = Custom(fake("b", &[], &[]), |r| r.provide(2u8));
    assert_eq!(assemble(&[&a]).unwrap().take::<u8>().unwrap(), 1);
    assert_eq!(
        error(&[&a, &b]),
        "module `b` failed to register: there already is a `u8`"
    );
}

#[test]
fn slots_are_separate_for_each_type() {
    let mut registry = Registry::default();
    registry.slot::<Vec<u8>>().push(1);
    registry.slot::<Vec<u8>>().push(2);
    registry.slot::<Vec<u16>>().push(3);
    assert_eq!(registry.take::<Vec<u8>>().unwrap(), [1, 2]);
    assert_eq!(registry.take::<Vec<u16>>().unwrap(), [3]);
    assert_eq!(
        registry.take::<Vec<u8>>().unwrap_err().to_string(),
        "no module in the list registered a `alloc::vec::Vec<u8>`"
    );
}
