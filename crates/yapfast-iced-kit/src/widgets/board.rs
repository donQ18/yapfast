//! Where marked widgets are in the window as it's drawn, those in a list that
//! scrolls too, for what something other than iced paints over them.

use std::cell::{Cell, RefCell};

use iced::{Rectangle, Renderer, Vector};

use super::{At, Element, Hooks, Stateless, Wrap};

/// What was drawn last: each marked widget's key and its bounds in the
/// window, and the part of the window its list shows in.
#[derive(Default)]
pub struct Board {
    /// The list's top left as it shows.
    corner: Cell<Vector>,
    marked: RefCell<Vec<(u64, Rectangle)>>,
}

/// A widget whose place its [`Board`] notes as it's drawn.
pub struct Mark<'a> {
    board: &'a Board,
    key: u64,
}

impl<'a> Mark<'a> {
    pub fn new<M>(
        child: impl Into<Element<'a, M>>,
        board: &'a Board,
        key: u64,
    ) -> Wrap<'a, Self, M> {
        Wrap::new(child, Self { board, key })
    }
}

impl<M> Hooks<M> for Mark<'_> {
    type State = Stateless;

    fn draw(
        &self,
        _: &Stateless,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        // A list draws its rows where they are in all of it, with a viewport
        // of the part that shows.
        let scrolled = Vector::new(at.viewport.x, at.viewport.y) - self.board.corner.get();
        self.board
            .marked
            .borrow_mut()
            .push((self.key, at.bounds - scrolled));
        child(renderer);
    }
}

/// The list the marked widgets are in; each time it's drawn, `tell` hears
/// where they are and the part of the window it shows in.
pub struct Marked<'a, F> {
    board: &'a Board,
    tell: F,
}

impl<'a, F: Fn(&[(u64, Rectangle)], Rectangle)> Marked<'a, F> {
    pub fn new<M>(
        child: impl Into<Element<'a, M>>,
        board: &'a Board,
        tell: F,
    ) -> Wrap<'a, Self, M> {
        Wrap::new(child, Self { board, tell })
    }
}

impl<M, F: Fn(&[(u64, Rectangle)], Rectangle)> Hooks<M> for Marked<'_, F> {
    type State = Stateless;

    fn draw(
        &self,
        _: &Stateless,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        let shows = at.bounds.intersection(&at.viewport).unwrap_or_default();
        self.board.corner.set(Vector::new(shows.x, shows.y));
        self.board.marked.borrow_mut().clear();
        child(renderer);
        (self.tell)(&self.board.marked.borrow(), shows);
    }
}
