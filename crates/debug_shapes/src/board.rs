// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{MAX_VIEWS, Shape, is_view_name};
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::mem;
use std::time::Duration;

/// On one board. More are left out.
pub const MAX_SHAPES: usize = 4096;

thread_local! {
    /// The one that collects now.
    static PRESENT: RefCell<Option<Board>> = const { RefCell::new(None) };
}

/// Collects the shapes of the views that someone wants to see.
#[derive(Debug, Default)]
pub struct Board {
    views: BTreeSet<String>,
    shapes: Vec<Drawn>,
    now: Duration,
}

#[derive(Debug)]
struct Drawn {
    view: String,
    shape: Shape,
    /// `None` is only until the next [`Board::begin`].
    until: Option<Duration>,
}

impl Board {
    /// Chooses the views that are on, instead of those before. Names that no view can have
    /// are left out, and those after [`MAX_VIEWS`].
    pub fn show(&mut self, views: impl IntoIterator<Item = String>) {
        let views = views.into_iter().filter(|name| is_view_name(name));
        self.views = views.take(MAX_VIEWS).collect();
        let views = &self.views;
        self.shapes.retain(|drawn| views.contains(&drawn.view));
    }

    /// Those that are on, in the order of the alphabet.
    pub fn views(&self) -> impl ExactSizeIterator<Item = &str> {
        self.views.iter().map(String::as_str)
    }

    pub fn is_on(&self, view: &str) -> bool {
        self.views.contains(view)
    }

    /// Starts the next frame or step at this time, by any clock. What was drawn for one
    /// frame is gone, and so is what has been there for long enough.
    pub fn begin(&mut self, now: Duration) {
        self.now = now;
        self.shapes
            .retain(|drawn| drawn.until.is_some_and(|until| now < until));
    }

    /// Gets what modules [`draw`] on this thread until `run` returns.
    pub fn collect<T>(&mut self, run: impl FnOnce() -> T) -> T {
        if self.views.is_empty() {
            // One further out must not get what is not meant for it.
            let _outer = Outer(PRESENT.replace(None));
            return run();
        }
        let outer = Outer(PRESENT.replace(Some(mem::take(self))));
        let result = run();
        if let Some(present) = PRESENT.take() {
            *self = present;
        }
        drop(outer);
        result
    }

    /// Adds one, as [`draw`] does.
    pub fn draw(&mut self, view: &str, shape: Shape) {
        self.add(view, shape, None);
    }

    /// Adds one, as [`keep`] does.
    pub fn keep(&mut self, view: &str, shape: Shape, time: Duration) {
        self.add(view, shape, Some(self.now.saturating_add(time)));
    }

    fn add(&mut self, view: &str, shape: Shape, until: Option<Duration>) {
        if self.shapes.len() < MAX_SHAPES && self.is_on(view) && shape.is_finite() {
            self.shapes.push(Drawn {
                view: view.into(),
                shape,
                until,
            });
        }
    }

    /// All shapes with their views, oldest first.
    pub fn shapes(&self) -> impl DoubleEndedIterator<Item = (&str, &Shape)> {
        self.shapes.iter().map(|drawn| (&*drawn.view, &drawn.shape))
    }
}

/// Puts the board back that collected before, also after a panic.
struct Outer(Option<Board>);

impl Drop for Outer {
    fn drop(&mut self) {
        PRESENT.set(self.0.take());
    }
}

/// Whether someone wants to see this view, for shapes that take time to find.
pub fn is_on(view: &str) -> bool {
    PRESENT.with_borrow(|board| board.as_ref().is_some_and(|board| board.is_on(view)))
}

/// Whether someone wants to see any view.
pub fn is_any_on() -> bool {
    PRESENT.with_borrow(Option::is_some)
}

/// What the board that collects now has so far, to draw it before it is done.
pub fn collected() -> Vec<Shape> {
    PRESENT.with_borrow(|board| {
        let shapes = board.iter().flat_map(Board::shapes);
        shapes.map(|(_, shape)| shape.clone()).collect()
    })
}

/// Shows a shape in this frame, or this step of a server.
pub fn draw(view: &str, shape: Shape) {
    PRESENT.with_borrow_mut(|board| {
        if let Some(board) = board {
            board.draw(view, shape);
        }
    });
}

/// Shows a shape for this long, such as for something that is over at once.
pub fn keep(view: &str, shape: Shape, time: Duration) {
    PRESENT.with_borrow_mut(|board| {
        if let Some(board) = board {
            board.keep(view, shape, time);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    const SECOND: Duration = Duration::from_secs(1);

    fn board(views: &[&str]) -> Board {
        let mut board = Board::default();
        board.show(views.iter().map(|name| (*name).into()));
        board.begin(SECOND);
        board
    }

    fn sphere() -> Shape {
        Shape::sphere(Vec3::ONE, 1.0)
    }

    #[test]
    fn only_what_someone_wants_to_see_is_kept() {
        let mut board = board(&["a", "Not a name"]);
        assert_eq!(board.views().collect::<Vec<_>>(), ["a"]);
        draw("a", sphere());
        board.collect(|| {
            assert!(is_on("a") && !is_on("b"));
            draw("a", sphere());
            draw("b", sphere());
            draw("a", Shape::sphere(Vec3::NAN, 1.0));
            keep("a", Shape::label(Vec3::ZERO, "x\ny"), SECOND);
            assert_eq!(collected().len(), 2);
        });
        assert!(!is_on("a") && collected().is_empty());
        assert_eq!(board.shapes().count(), 2);
        board.begin(SECOND * 3 / 2);
        let label = Shape::label(Vec3::ZERO, "x y");
        assert_eq!(board.shapes().collect::<Vec<_>>(), [("a", &label)]);
        board.begin(SECOND * 2);
        assert_eq!(board.shapes().count(), 0);
        board.collect(|| draw("a", sphere()));
        board.show(["b".into()]);
        assert_eq!(board.shapes().count(), 0);
    }

    #[test]
    fn a_server_inside_a_client_has_its_own_shapes() {
        let (mut client, mut server) = (board(&["a"]), board(&["b"]));
        let mut silent = Board::default();
        client.collect(|| {
            server.collect(|| draw("b", sphere()));
            silent.collect(|| draw("a", sphere()));
            assert!(is_on("a"));
            draw("a", sphere());
        });
        assert_eq!((client.shapes().count(), server.shapes().count()), (1, 1));
        let panicked = std::panic::catch_unwind(|| board(&["a"]).collect(|| panic!("as wanted")));
        assert!(panicked.is_err());
        assert!(!is_on("a"));
    }

    #[test]
    fn there_is_a_limit() {
        let mut board = board(&["a"]);
        (0..=MAX_SHAPES).for_each(|_| board.draw("a", sphere()));
        assert_eq!(board.shapes().count(), MAX_SHAPES);
    }
}
