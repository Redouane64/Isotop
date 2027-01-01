// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Input methods put characters together from several keys, such as for Chinese or
//! Japanese.

use platform_api::Composing;
use std::collections::HashSet;
use std::ops::Range;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::Ime;
use winit::keyboard::{Key, KeyCode, ModifiersState, NamedKey};
use winit::window::Window;

#[derive(Default)]
pub struct Composition {
    /// What winit knows. It allows input methods only when asked.
    is_allowed: bool,
    area: Option<Area>,
    now: Option<Composing>,
}

/// The place of the caret, in whole pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Area {
    at: [i32; 2],
    size: [u32; 2],
}

impl Area {
    fn new([left, top, right, bottom]: [f32; 4]) -> Self {
        // Numbers that are too large, or none at all, become ones that fit.
        let size = |from: f32, to: f32| ((to - from).ceil() as u32).max(1);
        Self {
            at: [left.floor() as i32, top.floor() as i32],
            size: [size(left, right), size(top, bottom)],
        }
    }
}

/// What winit has to be told, in this order.
#[derive(Debug, Default, PartialEq, Eq)]
struct Request {
    allow: Option<bool>,
    area: Option<Area>,
}

impl Composition {
    pub fn set_caret(&mut self, window: &Window, place: Option<[f32; 4]>) {
        let Request { allow, area } = self.request(place);
        if let Some(is_allowed) = allow {
            window.set_ime_allowed(is_allowed);
        }
        if let Some(Area { at, size }) = area {
            window.set_ime_cursor_area(
                PhysicalPosition::new(at[0], at[1]),
                PhysicalSize::new(size[0], size[1]),
            );
        }
    }

    /// The same place again needs nothing.
    fn request(&mut self, place: Option<[f32; 4]>) -> Request {
        let area = place.map(Area::new);
        let is_allowed = area.is_some();
        if !is_allowed {
            self.now = None;
        }
        let was_allowed = std::mem::replace(&mut self.is_allowed, is_allowed);
        let had = std::mem::replace(&mut self.area, area);
        Request {
            allow: (was_allowed != is_allowed).then_some(is_allowed),
            area: area.filter(|_| had != area),
        }
    }

    pub fn now(&self) -> Option<&Composing> {
        self.now.as_ref()
    }

    pub fn forget(&mut self) {
        self.now = None;
    }

    /// Returns the characters that are finished.
    pub fn change(&mut self, event: Ime) -> Vec<char> {
        // This can still come after the text field lost the focus.
        if !self.is_allowed {
            return Vec::new();
        }
        match event {
            // Wayland forgets the place while another window has the focus.
            Ime::Enabled => self.area = None,
            Ime::Preedit(text, active) => self.now = composing(text, active),
            // The text before it is over, which winit says separately.
            Ime::Commit(text) => return text.chars().filter(|c| !c.is_control()).collect(),
            Ime::Disabled => self.now = None,
        }
        Vec::new()
    }

    /// Whether a key that was pressed is for the input method. Where the key that starts or
    /// finishes a composition also comes as a key, which is only on Windows, it is called
    /// `Process`. The other systems keep it, or send it when the input method passes it on.
    /// Shift and the like change nothing on their own, and the key after them may not be for
    /// the input method.
    pub fn takes(&self, code: KeyCode, key: &Key) -> bool {
        let is_process = *key == Key::Named(NamedKey::Process);
        !is_modifier(code) && (self.now.is_some() || is_process)
    }
}

fn is_modifier(code: KeyCode) -> bool {
    use KeyCode::*;
    matches!(
        code,
        ShiftLeft | ShiftRight | ControlLeft | ControlRight | AltLeft | AltRight
    )
}

/// The keys that the app knows to be down. While something is composed, X11 and macOS don't
/// say that they are released, so they would stay down forever.
#[derive(Default)]
pub struct Held(HashSet<KeyCode>);

impl Held {
    pub fn change(&mut self, code: KeyCode, pressed: bool) {
        match pressed {
            true => self.0.insert(code),
            false => self.0.remove(&code),
        };
    }

    /// All of them except Shift and the like, which `modifiers` are about.
    pub fn release(&mut self) -> Vec<KeyCode> {
        self.0.extract_if(|code| !is_modifier(*code)).collect()
    }

    /// Those that the system says are no longer down.
    pub fn release_modifiers(&mut self, now: ModifiersState) -> Vec<KeyCode> {
        use KeyCode::*;
        let is_over = |code: &KeyCode| match code {
            ShiftLeft | ShiftRight => !now.shift_key(),
            ControlLeft | ControlRight => !now.control_key(),
            AltLeft | AltRight => !now.alt_key(),
            _ => false,
        };
        self.0.extract_if(is_over).collect()
    }
}

/// `active` comes from the input method, so it can be wrong.
fn composing(text: String, active: Option<(usize, usize)>) -> Option<Composing> {
    let is_inside = |range: &Range<usize>| text.get(range.clone()).is_some();
    let active = active.map(|(start, end)| start..end).filter(is_inside);
    (!text.is_empty()).then_some(Composing { text, active })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLACE: Option<[f32; 4]> = Some([10.0, 20.5, 11.5, 40.0]);

    fn preedit(text: &str, active: Option<(usize, usize)>) -> Ime {
        Ime::Preedit(text.into(), active)
    }

    fn allowed() -> Composition {
        let mut composition = Composition::default();
        composition.request(PLACE);
        composition
    }

    #[test]
    fn winit_hears_only_of_changes() {
        let mut composition = Composition::default();
        assert_eq!(composition.request(None), Request::default());
        let area = Some(Area {
            at: [10, 20],
            size: [2, 20],
        });
        let allow = Some(true);
        assert_eq!(composition.request(PLACE), Request { allow, area });
        assert_eq!(composition.request(PLACE), Request::default());
        let moved = composition.request(Some([12.0, 20.0, 12.0, 40.0]));
        assert_eq!(moved.allow, None);
        assert_eq!(moved.area.unwrap().size, [1, 20], "never empty");
        let allow = Some(false);
        assert_eq!(composition.request(None), Request { allow, area: None });
        assert_eq!(composition.request(None), Request::default());
    }

    #[test]
    fn an_input_method_that_starts_hears_the_place_again() {
        let mut composition = allowed();
        composition.change(Ime::Enabled);
        let again = composition.request(PLACE);
        assert_eq!(again.allow, None);
        assert_eq!(again.area, Some(Area::new(PLACE.unwrap())));
    }

    #[test]
    fn strange_places_become_ones_that_fit() {
        let area = Area::new([f32::NAN, f32::INFINITY, -1e30, f32::NEG_INFINITY]);
        assert_eq!((area.at, area.size), ([0, i32::MAX], [1, 1]));
    }

    #[test]
    fn a_composition_becomes_text() {
        let mut composition = allowed();
        let (letter, enter) = (Key::Character("n".into()), Key::Named(NamedKey::Enter));
        assert!(!composition.takes(KeyCode::KeyN, &letter));
        assert_eq!(composition.change(preedit("にほ", Some((3, 6)))), []);
        let now = composition.now().unwrap();
        assert_eq!((now.text.as_str(), &now.active), ("にほ", &Some(3..6)));
        assert!(
            composition.takes(KeyCode::KeyN, &letter) && composition.takes(KeyCode::Enter, &enter)
        );
        // The end, as every system sends it.
        assert_eq!(composition.change(preedit("", None)), []);
        assert_eq!(composition.now(), None);
        let finished = composition.change(Ime::Commit("日\r本\u{8}".into()));
        assert_eq!(finished, ['日', '本']);
        assert!(!composition.takes(KeyCode::Enter, &enter));
    }

    #[test]
    fn windows_marks_the_keys_of_input_methods() {
        assert!(Composition::default().takes(KeyCode::KeyN, &Key::Named(NamedKey::Process)));
    }

    #[test]
    fn a_composition_ends_with_its_text_field() {
        let mut composition = allowed();
        let mut start = |end: &dyn Fn(&mut Composition)| {
            composition.request(PLACE);
            composition.change(preedit("a", None));
            assert!(composition.now().is_some());
            end(&mut composition);
            composition.now().cloned()
        };
        assert_eq!(start(&|c| c.forget()), None);
        assert_eq!(start(&|c| drop(c.change(Ime::Disabled))), None);
        assert_eq!(start(&|c| assert!(c.request(None).area.is_none())), None);
        // What is still on its way isn't for the game.
        assert_eq!(composition.change(preedit("a", None)), []);
        assert_eq!(composition.now(), None);
        assert_eq!(composition.change(Ime::Commit("w".into())), []);
    }

    #[test]
    fn wrong_ranges_are_not_shown() {
        let active = |start, end| composing("aé".into(), Some((start, end))).unwrap().active;
        assert_eq!(active(1, 3), Some(1..3));
        assert_eq!(active(3, 3), Some(3..3));
        for (start, end) in [(0, 2), (2, 3), (3, 1), (0, 4), (9, 9), (usize::MAX, 0)] {
            assert_eq!(active(start, end), None, "{start}..{end}");
        }
        assert_eq!(composing(String::new(), Some((0, 0))), None);
    }

    #[test]
    fn modifiers_are_never_for_the_input_method() {
        let mut composition = allowed();
        composition.change(preedit("가", None));
        for key in [NamedKey::Shift, NamedKey::Process] {
            assert!(!composition.takes(KeyCode::ShiftLeft, &Key::Named(key)));
        }
    }

    #[test]
    fn keys_don_t_stay_down_while_something_is_composed() {
        use KeyCode::{ArrowLeft, ControlLeft, Delete, ShiftLeft};
        let mut held = Held::default();
        for code in [ShiftLeft, ControlLeft, ArrowLeft, Delete] {
            held.change(code, true);
        }
        held.change(Delete, false);
        assert_eq!(held.release(), [ArrowLeft]);
        let both = ModifiersState::SHIFT | ModifiersState::CONTROL;
        assert!(held.release_modifiers(both).is_empty());
        assert_eq!(held.release_modifiers(ModifiersState::CONTROL), [ShiftLeft]);
        assert_eq!(
            held.release_modifiers(ModifiersState::empty()),
            [ControlLeft]
        );
        assert!(held.release().is_empty());
    }
}
