//! The marks a theme draws on a page. Each is the geometry of one drawing, measured from the thing
//! it marks, and draws itself as a [`Mark`] with any [`Tool`] in any [`Hand`]. Seed its chance
//! with the mark's name (`Mulberry::from(Seed::of(name))`) and the same name and geometry draw the
//! same mark; a mark of several lines draws line `i` from the chance's fork `i`, so from the seed
//! `{name}{i}`.
//!
//! ```
//! use freehand::mark::Frame;
//! use freehand::{Hand, Mark, Mulberry, Pencil, Point, Rectangle, Seed};
//!
//! let around = Rectangle { top_left: Point::new(0.0, 0.0), bottom_right: Point::new(100.0, 40.0) };
//! let frame = Frame { around, slack: 3.0 };
//! let paths = frame.draw(&Hand::default(), &Pencil::new(2.6), &mut Mulberry::from(Seed::of("box")));
//! assert_eq!(paths.len(), 4);
//! ```

use alloc::vec;
use alloc::vec::Vec;
use core::borrow::Borrow;

use crate::centreline::{Centreline, Ellipse};
use crate::chance::Chance;
use crate::hand::Hand;
use crate::path::Paths;
use crate::point::{Point, Rectangle};
use crate::{Highlighter, Mark, Tool};

/// A quick straight line from `from` to `to`, overshooting a little: a rule.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    /// Where the line is meant to start.
    pub from: Point,
    /// Where it is meant to end.
    pub to: Point,
}

impl Mark for Line {
    fn draw<T: Tool, C: Chance>(&self, hand: &Hand, tool: &T, chance: &mut C) -> Paths {
        let centre = Centreline::straight(self.from, self.to, chance);
        tool.ink(&centre, hand, chance).into()
    }
}

/// A line under a box `width` wide, at height `y` (the box's bottom, or its middle for a strike),
/// running 2 px past each side and tilted by up to 2 px.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Underline {
    /// The width of the box underlined.
    pub width: f64,
    /// The height the line runs at.
    pub y: f64,
}

impl Mark for Underline {
    fn draw<T: Tool, C: Chance>(&self, hand: &Hand, tool: &T, chance: &mut C) -> Paths {
        let from = Point::new(-2.0, self.y + chance.draw() * 2.0);
        let to = Point::new(self.width + 2.0, self.y - chance.draw() * 2.0);
        Line { from, to }.draw(hand, tool, chance)
    }
}

/// A box drawn as four quick lines between corners that each miss their place by up to
/// `slack / 2` pixels, so the lines cross at the corners. Drawn large, it stretches as a border
/// image and keeps its wobble.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    /// The box it is drawn around.
    pub around: Rectangle,
    /// How far, across both directions, each corner may miss.
    pub slack: f64,
}

impl Mark for Frame {
    /// Four paths, clockwise from the top; line `i` draws from `chance.fork(i)`.
    fn draw<T: Tool, C: Chance>(&self, hand: &Hand, tool: &T, chance: &mut C) -> Paths {
        let corners = self.around.jittered(self.slack, chance);
        corners
            .iter()
            .zip(corners.iter().cycle().skip(1))
            .enumerate()
            .flat_map(|(i, (from, to))| Line { from: *from, to: *to }.draw(hand, tool, &mut chance.fork(i)))
            .collect()
    }
}

/// An ellipse drawn in one go, its ends overlapping when it turns past once: a ring around a
/// number, or a scribbled bullet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ring(pub Ellipse);

impl Mark for Ring {
    fn draw<T: Tool, C: Chance>(&self, hand: &Hand, tool: &T, chance: &mut C) -> Paths {
        tool.ink(&Centreline::from(self.0), hand, chance).into()
    }
}

/// A bucket fill behind a box: its corners missed by up to 2 px, the whole shape moved by `shift`,
/// the way every fill of a page misses its lines the same way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fill {
    /// The box it fills.
    pub behind: Rectangle,
    /// How far the whole fill misses the box.
    pub shift: Point,
}

impl Mark for Fill {
    fn draw<T: Tool, C: Chance>(&self, hand: &Hand, tool: &T, chance: &mut C) -> Paths {
        let corners = self.behind.jittered(4.0, chance).map(|corner| corner + self.shift);
        tool.ink(&corners.into_iter().collect(), hand, chance).into()
    }
}

/// A patch of paint to lay as a nine-slice (`border-image` with `fill` and `round`): a bucket fill
/// whose ragged edge runs through the middle of a band [`BAND`](Self::BAND) wide round the patch,
/// so the stylesheet cuts the band off as the slice and the edge lands exactly on the box it is
/// laid on.
///
/// Its edges are one short tile each, [`TILE_X`](Self::TILE_X) pixels along the top and the
/// bottom and [`TILE_Y`](Self::TILE_Y) along the sides, drawn so that the tile joins itself end
/// to end: the stylesheet repeats it (`round`) instead of stretching it, so a box of any size has
/// the edge of one wobble, at about the size it was drawn. A long edge squeezed into a short box
/// is what made the old square's edge fuzzy, its ragged points a pixel or two apart.
///
/// The edge is the curve through the midpoints of control points [`STEP`](Self::STEP) apart, each
/// off its line by up to [`JITTER`](Self::JITTER) pixels, the highlighter's own. A tile starts and
/// ends on the midpoint to the next control, so the controls before its first and after its last
/// are the last and the first again: the corners are those controls, which is why they are not
/// jittered on their own. [`Swatch::marker`] is the pass-through tool the controls go through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Swatch;

impl Swatch {
    /// The width of the band round it, in pixels: the slice of the nine-slice.
    pub const BAND: f64 = 16.0;

    /// How far apart the controls of an edge are: twice the corner's reach, so a corner sits on
    /// the band's middle.
    pub const STEP: f64 = 16.0;

    /// How far a control may miss its line, across, in pixels: the highlighter's default.
    pub const JITTER: f64 = 1.6;

    /// The length of the tile along the top and the bottom, in pixels.
    pub const TILE_X: f64 = 4.0 * Self::STEP;

    /// The length of the tile along the sides, in pixels.
    pub const TILE_Y: f64 = 2.0 * Self::STEP;

    /// The width of the drawing, in pixels, as a whole number for the file that holds it.
    pub const WIDTH: u32 = 96;

    /// The height of the drawing, in pixels, as a whole number for the file that holds it.
    pub const HEIGHT: u32 = 64;

    /// The tool its controls go through: it adds nothing, since each edge of a highlighter's pass
    /// would otherwise be cut into steps of its own that no tile could repeat.
    pub const fn marker() -> Highlighter {
        Highlighter { spacing: 1000.0, jitter: 0.0 }
    }

    /// `N` offsets across an edge, each up to [`JITTER`](Self::JITTER) wide.
    fn offsets<const N: usize, C: Chance>(chance: &mut C) -> [f64; N] {
        core::array::from_fn(|_| (chance.draw() - 0.5) * Self::JITTER)
    }

    /// The `k`th control of an edge that starts a band in, `step` along.
    fn along(k: u8) -> f64 {
        Self::BAND + (f64::from(k) + 0.5) * Self::STEP
    }

    /// The controls, clockwise from the top left corner: a corner is the control the edge before
    /// it ends on and the edge after it starts from, so it takes its offset across each edge from
    /// the control that edge repeats.
    fn controls<C: Chance>(chance: &mut C) -> Vec<Point> {
        let (width, height) = (f64::from(Self::WIDTH), f64::from(Self::HEIGHT));
        let (near, right, bottom) = (Self::BAND / 2.0, width - Self::BAND / 2.0, height - Self::BAND / 2.0);
        let top: [f64; 4] = Self::offsets(chance);
        let side: [f64; 2] = Self::offsets(chance);
        let base: [f64; 4] = Self::offsets(chance);
        let left: [f64; 2] = Self::offsets(chance);
        let mut points = vec![Point::new(near + left[0], near + top[3])];
        points.extend((0u8..).zip(top).map(|(k, off)| Point::new(Self::along(k), near + off)));
        points.push(Point::new(right + side[1], near + top[0]));
        points.extend((0u8..).zip(side).map(|(k, off)| Point::new(right + off, Self::along(k))));
        points.push(Point::new(right + side[0], bottom + base[3]));
        points.extend((0u8..).zip(base).map(|(k, off)| Point::new(width - Self::along(k), bottom + off)));
        points.push(Point::new(near + left[1], bottom + base[0]));
        points.extend((0u8..).zip(left).map(|(k, off)| Point::new(near + off, height - Self::along(k))));
        points
    }
}

impl Mark for Swatch {
    /// One path: the corners and the controls of each edge.
    fn draw<T: Tool, C: Chance>(&self, hand: &Hand, tool: &T, chance: &mut C) -> Paths {
        tool.ink(&Self::controls(chance).into_iter().collect(), hand, chance).into()
    }
}

/// One pass over the shape with these corners, in any container of points: tape, or a highlight
/// behind words.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Patch<P>(pub P);

impl<P: AsRef<[Point]>> Mark for Patch<P> {
    fn draw<T: Tool, C: Chance>(&self, hand: &Hand, tool: &T, chance: &mut C) -> Paths {
        tool.ink(&self.0.as_ref().iter().copied().collect(), hand, chance).into()
    }
}

/// Any centreline, owned or borrowed, drawn as it is. A loop that comes back near its start
/// (within a fifth of its length) would enclose its middle and fill solid, so it is drawn in two
/// overlapping arcs, the way a hand draws a circle in two goes; each arc is one path.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawn<L>(pub L);

impl<L: Borrow<Centreline>> Mark for Drawn<L> {
    /// One path, or two for a loop, both drawing from `chance` in turn.
    fn draw<T: Tool, C: Chance>(&self, hand: &Hand, tool: &T, chance: &mut C) -> Paths {
        let line = self.0.borrow();
        let points = line.points();
        let closed = match (points.first(), points.last()) {
            (Some(first), Some(last)) => points.len() > 8 && first.distance(*last) < line.length() * 0.2,
            _ => false,
        };
        let half = points.len() / 2;
        match (closed, line.part(0..half + 2), line.part(half..points.len())) {
            (true, Some(one), Some(two)) => [one, two].iter().map(|arc| tool.ink(arc, hand, chance)).collect(),
            _ => tool.ink(line, hand, chance).into(),
        }
    }
}
