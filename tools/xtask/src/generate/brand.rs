//! `brand/figure.toml` into the logo, mark and favicon, drawn with the freehand pen, and into the
//! drawings of the landing page, which are written into the folder of the site that shows them.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path as FilePath, PathBuf};

use freehand::mark::Swatch;
use freehand::{Centreline, Ellipse, Hand, Highlighter, Mark, Mulberry, Path, Pencil, Point, Seed};
use serde::Deserialize;
use token::Colour;

use crate::Task;
use crate::error::{Error, Flaw};
use crate::generate::output::{Files, Generator};

/// `cargo xtask brand`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Brand;

impl Brand {
    /// The directory a drawing is written into, as `<name>.svg`, unless it names another.
    const DIR: &'static str = "brand";

    /// The file a drawing named `name` is written to, in `folder`.
    fn file(folder: &str, name: &str) -> PathBuf {
        FilePath::new(folder).join(format!("{name}.svg"))
    }
}

impl Generator for Brand {
    const TASK: Task = Task::Brand;
    const SOURCE: &'static str = "brand/figure.toml";
    type Source = Figure;

    fn generate(&self, figure: &Figure, files: &mut Files<'_>) -> Result<(), Error> {
        let mut folders = std::collections::BTreeSet::from([Self::DIR]);
        for drawing in &figure.drawing {
            let sheet = Sheet { figure, drawing };
            let whole = sheet.paint(Cut::Whole)?.to_string();
            let folder = drawing.folder.as_deref().unwrap_or(Self::DIR);
            folders.insert(folder);
            for name in std::iter::once(&drawing.name).chain(&drawing.copies) {
                files.put(Self::file(folder, name), &whole)?;
            }
            if let Some(open) = &drawing.open {
                files.put(Self::file(folder, open), sheet.paint(Cut::Open(open))?.to_string())?;
            }
        }
        folders.insert(Patch::FOLDER);
        for colour in Patch::COLOURS {
            for hand in 1..=Patch::HANDS {
                let patch = Patch { colour, hand };
                files.put(PathBuf::from(Patch::FOLDER).join(patch.file()), patch.to_string())?;
            }
        }
        folders.into_iter().try_for_each(|folder| files.claim(folder, "svg"))
    }
}

/// The figure file: named polygons, and the drawings made of them.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Figure {
    polygon: BTreeMap<String, Vec<Xy>>,
    drawing: Vec<Drawing>,
}

impl TryFrom<toml::Table> for Figure {
    type Error = toml::de::Error;

    fn try_from(table: toml::Table) -> Result<Self, toml::de::Error> {
        toml::Value::Table(table).try_into()
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Drawing {
    name: String,
    /// The folder it is written into, relative to the root: `brand` unless it is the picture of a
    /// site, which holds it beside its pages.
    folder: Option<String>,
    /// A second file, drawn without the parts marked `head`.
    open: Option<String>,
    /// Other names the same drawing is written under.
    #[serde(default)]
    copies: Vec<String>,
    size: Size,
    /// Whether the drawing stretches to any box, as a mark drawn along a line or round a frame
    /// does, instead of keeping its proportions.
    #[serde(default)]
    stretch: bool,
    hand: Shake,
    /// How the drawing draws itself in when it is shown, if it does.
    reveal: Option<Reveal>,
    /// How far every fill misses its lines.
    shift: Xy,
    place: Place,
    #[serde(default)]
    fill: Vec<Fill>,
    #[serde(default)]
    stroke: Vec<Stroke>,
    /// Words written in the pen's face over the drawing.
    #[serde(default)]
    text: Vec<Caption>,
}

/// A face a drawing carries inside its file, cut down to the letters its words use: a drawing
/// shown as an image cannot reach the page's fonts, so it brings its own.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Face {
    Regular,
    Bold,
}

impl Face {
    /// The subset, cut from the page's Gaegu with `python3 -m fontTools.subset` (see `glyphs`).
    const fn bytes(self) -> &'static [u8] {
        match self {
            Self::Regular => include_bytes!("../../../../brand/fonts/gaegu-regular-subset.ttf"),
            Self::Bold => include_bytes!("../../../../brand/fonts/gaegu-bold-subset.ttf"),
        }
    }

    /// The letters the subset holds: the text it was cut with.
    const fn glyphs(self) -> &'static str {
        match self {
            Self::Regular => "README.md, notes/vault you.uses.ink",
            Self::Bold => "bye!",
        }
    }

    /// The CSS weight of the face.
    const fn weight(self) -> u16 {
        match self {
            Self::Regular => 400,
            Self::Bold => 700,
        }
    }
}

impl fmt::Display for Face {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(match self {
            Self::Regular => "regular",
            Self::Bold => "bold",
        })
    }
}

/// Bytes as the base64 of a `data:` URL.
struct Base64<'a>(&'a [u8]);

impl fmt::Display for Base64<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        for chunk in self.0.chunks(3) {
            let word = chunk.iter().enumerate().fold(0u32, |word, (n, byte)| word | (u32::from(*byte) << (16 - 8 * n)));
            for n in 0..4 {
                if n <= chunk.len() {
                    let digit = DIGITS.get(((word >> (18 - 6 * n)) & 63) as usize).copied().unwrap_or(b'=');
                    write!(out, "{}", char::from(digit))?;
                } else {
                    out.write_str("=")?;
                }
            }
        }
        Ok(())
    }
}

/// Words at a place of a drawing, in a face, in a paint-box colour.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Caption {
    /// Where the baseline starts.
    at: Xy,
    /// The size in pixels of the drawing.
    size: f64,
    face: Face,
    colour: String,
    /// The tracking in thousandths of an em, as the page's text has it (`-45` is `-.045em`).
    tracking: i32,
    say: String,
}

/// How a drawing draws itself in: its strokes one after another, then its fills, in steps.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct Reveal {
    /// Milliseconds between the start of one stroke and the start of the next.
    stagger: u32,
    /// Milliseconds before the first stroke starts.
    delay: u32,
}

impl Reveal {
    /// Milliseconds a stroke takes to draw in.
    const STROKE: u32 = 300;
    /// Milliseconds a fill takes to swipe in.
    const SWIPE: u32 = 320;
    /// Milliseconds between the last stroke and the first fill.
    const PAUSE: u32 = 80;
    /// Milliseconds between one fill and the next.
    const GAP: u32 = 140;

    /// When stroke `n` starts.
    const fn stroke(self, n: usize) -> usize {
        self.delay as usize + n * self.stagger as usize
    }

    /// When fill `n` starts, after `strokes` strokes.
    const fn fill(self, strokes: usize, n: usize) -> usize {
        self.stroke(strokes) + Self::PAUSE as usize + n * Self::GAP as usize
    }
}

/// A point of the figure file, `[x, y]`.
#[derive(Debug, Clone, Copy, Deserialize)]
struct Xy([f64; 2]);

impl From<Xy> for Point {
    fn from(Xy([x, y]): Xy) -> Self {
        Self::new(x, y)
    }
}

/// A drawing's size in pixels, `[width, height]`.
#[derive(Debug, Clone, Copy, Deserialize)]
struct Size([u32; 2]);

impl Size {
    /// The SVG `viewBox` of a drawing this size.
    fn view(self) -> String {
        let Self([w, h]) = self;
        format!("0 0 {w} {h}")
    }
}

/// How much the hand shakes.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Shake {
    wobble: f64,
    tremor: f64,
}

impl From<&Shake> for Hand {
    fn from(shake: &Shake) -> Self {
        Self { wobble: shake.wobble, tremor: shake.tremor }
    }
}

/// Where a drawing puts the named polygons: scaled, then moved.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Place {
    offset: Xy,
    scale: f64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Fill {
    shape: Shape,
    colour: String,
    #[serde(default)]
    head: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stroke {
    line: Shape,
    weight: f64,
    #[serde(default = "Stroke::ink")]
    colour: String,
    #[serde(default)]
    head: bool,
}

impl Stroke {
    /// The colour a stroke is drawn in unless it names one.
    fn ink() -> String {
        Colour::Ink.name().to_owned()
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
enum Shape {
    /// Points as given.
    Points(Vec<Xy>),
    /// A placed straight line that ends exactly at `to`.
    Segment {
        from: Xy,
        to: Xy,
    },
    Quad {
        from: Xy,
        control: Xy,
        to: Xy,
        #[serde(default = "Shape::steps")]
        steps: u32,
    },
    Ellipse(Oval),
    /// An ellipse drawn as two overlapping arcs, the way a hand draws a circle in two goes, so
    /// its middle never fills.
    Ring(Oval),
    /// A named polygon's corners, as one line from the first to the last.
    Chain(String),
    /// A named polygon's corners, as a closed shape.
    Polygon(String),
}

impl Shape {
    /// The steps of a quad unless it says.
    const fn steps() -> u32 {
        24
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Oval {
    centre: Xy,
    radius: Xy,
    #[serde(default = "Oval::start")]
    from: f64,
    #[serde(default = "Oval::turns")]
    turns: f64,
    #[serde(default = "Oval::count")]
    points: u32,
}

impl Oval {
    /// Where an oval starts unless it says, in turns.
    const fn start() -> f64 {
        -0.4
    }

    /// How far round an oval goes unless it says.
    const fn turns() -> f64 {
        1.0
    }

    /// How many points an oval has unless it says.
    const fn count() -> u32 {
        64
    }

    fn line(&self) -> Centreline {
        Centreline::from(Ellipse::from(self))
    }
}

impl From<&Oval> for Ellipse {
    fn from(oval: &Oval) -> Self {
        let Oval { centre, radius, from, turns, points } = *oval;
        Self { centre: centre.into(), radius: radius.into(), from, turns, count: points }
    }
}

/// What is wrong with the figure.
#[derive(Debug)]
pub(crate) enum Problem {
    Polygon {
        drawing: String,
        name: String,
    },
    Colour {
        drawing: String,
        name: String,
    },
    Ring {
        drawing: String,
        points: u32,
    },
    /// A caption holds a letter its face's subset does not have, so a browser would draw it in
    /// another face.
    Glyph {
        drawing: String,
        face: Face,
        letter: char,
    },
}

impl fmt::Display for Problem {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Polygon { drawing, name } => write!(out, "{drawing}: no polygon `{name}` in [polygon]"),
            Self::Colour { drawing, name } => {
                let unknown = token::Unknown { kind: token::Kind::Colour, name, known: Colour::NAMES };
                write!(out, "{drawing}: {unknown}")
            }
            Self::Ring { drawing, points } => write!(out, "{drawing}: a ring of {points} points is too small to split"),
            Self::Glyph { drawing, face, letter } => write!(
                out,
                "{drawing}: the {face} subset has no `{letter}`; add it to `Face::glyphs` and cut the subset again (brand/fonts)"
            ),
        }
    }
}

impl From<Problem> for Error {
    fn from(problem: Problem) -> Self {
        Self::Source { path: Brand::SOURCE, flaw: Flaw::Brand(problem) }
    }
}

/// Which parts of a drawing are drawn: all of them, or all but the `head` parts under the
/// drawing's `open` name.
#[derive(Debug, Clone, Copy)]
enum Cut<'a> {
    Whole,
    Open(&'a str),
}

impl Cut<'_> {
    /// Whether a part is drawn, `head` saying whether it is marked so.
    const fn keeps(self, head: bool) -> bool {
        matches!(self, Self::Whole) || !head
    }
}

/// One drawing, ready to resolve shapes against the named polygons.
struct Sheet<'a> {
    figure: &'a Figure,
    drawing: &'a Drawing,
}

impl Sheet<'_> {
    fn polygon(&self, name: &str) -> Result<Centreline, Problem> {
        let corners = self
            .figure
            .polygon
            .get(name)
            .ok_or_else(|| Problem::Polygon { drawing: self.drawing.name.clone(), name: name.to_owned() })?;
        let place = &self.drawing.place;
        Ok(corners.iter().copied().map(Point::from).collect::<Centreline>().placed(place.offset.into(), place.scale))
    }

    /// The lines a shape is drawn as: one, or two for a ring.
    fn lines(&self, shape: &Shape) -> Result<Vec<Centreline>, Problem> {
        Ok(match shape {
            Shape::Points(points) => vec![points.iter().copied().map(Point::from).collect()],
            Shape::Segment { from, to } => vec![Centreline::segment((*from).into(), (*to).into())],
            Shape::Quad { from, control, to, steps } => {
                vec![Centreline::quad((*from).into(), (*control).into(), (*to).into(), *steps)]
            }
            Shape::Ellipse(oval) => vec![oval.line()],
            Shape::Ring(oval) => {
                let line = oval.line();
                let half = (oval.points / 2) as usize;
                let n = oval.points as usize;
                let arcs = half.checked_sub(2).and_then(|start| Some([line.part(0..half + 2)?, line.part(start..n)?]));
                let ring = Problem::Ring { drawing: self.drawing.name.clone(), points: oval.points };
                arcs.ok_or(ring)?.into()
            }
            Shape::Chain(name) => vec![Centreline::chain(self.polygon(name)?.points())],
            Shape::Polygon(name) => vec![self.polygon(name)?],
        })
    }

    fn colour(&self, name: &str) -> Result<Colour, Problem> {
        Colour::named(name).map_err(|_| Problem::Colour { drawing: self.drawing.name.clone(), name: name.to_owned() })
    }

    /// The fills and the ink of the drawing, cut as `cut` says. Its seeds are drawn from the
    /// name of the file it is written to.
    fn paint(&self, cut: Cut<'_>) -> Result<Picture, Problem> {
        let drawing = self.drawing;
        let name = match cut {
            Cut::Whole => drawing.name.as_str(),
            Cut::Open(name) => name,
        };
        Ok(Picture {
            size: drawing.size,
            stretch: drawing.stretch,
            reveal: drawing.reveal,
            fills: self.fills(cut, name)?,
            strokes: self.strokes(cut, name)?,
            words: self.words()?,
        })
    }

    /// The patches of the drawing that `cut` keeps, each shifted off its lines.
    fn fills(&self, cut: Cut<'_>, name: &str) -> Result<Vec<Painted>, Problem> {
        let drawing = self.drawing;
        let mut fills = Vec::new();
        for fill in drawing.fill.iter().filter(|f| cut.keeps(f.head)) {
            for line in self.lines(&fill.shape)? {
                let mut chance = Mulberry::from(Seed::of(name).and("f").and(fills.len()));
                let corners = line.moved(drawing.shift.into());
                fills.push(Painted {
                    d: Highlighter::default().fill(corners.points(), &mut chance),
                    colour: self.colour(&fill.colour)?,
                    trail: Trail::area(corners.points()),
                });
            }
        }
        Ok(fills)
    }

    /// The pencil strokes of the drawing that `cut` keeps.
    fn strokes(&self, cut: Cut<'_>, name: &str) -> Result<Vec<Painted>, Problem> {
        let hand = Hand::from(&self.drawing.hand);
        let mut strokes = Vec::new();
        for stroke in self.drawing.stroke.iter().filter(|s| cut.keeps(s.head)) {
            for line in self.lines(&stroke.line)? {
                let mut chance = Mulberry::from(Seed::of(name).and(strokes.len()));
                let traced = hand.trace(&line, &mut chance);
                strokes.push(Painted {
                    d: Pencil::new(stroke.weight).outline(&traced),
                    colour: self.colour(&stroke.colour)?,
                    trail: Trail::line(line.points(), stroke.weight),
                });
            }
        }
        Ok(strokes)
    }

    /// The captions of the drawing, each checked against the glyphs of its face.
    fn words(&self) -> Result<Vec<Words>, Problem> {
        let drawing = self.drawing;
        let mut words = Vec::new();
        for caption in &drawing.text {
            if let Some(letter) = caption.say.chars().find(|letter| !caption.face.glyphs().contains(*letter)) {
                return Err(Problem::Glyph { drawing: drawing.name.clone(), face: caption.face, letter });
            }
            words.push(Words {
                at: caption.at.into(),
                size: caption.size,
                face: caption.face,
                colour: self.colour(&caption.colour)?,
                tracking: caption.tracking,
                say: caption.say.clone(),
            });
        }
        Ok(words)
    }
}

/// One painted path of a drawing.
struct Painted {
    d: Path,
    colour: Colour,
    /// What a drawing that draws itself in reveals it with.
    trail: Trail,
}

impl Painted {
    /// Each path's outline and colour, as the SVG writes them.
    fn shown(painted: &[Self]) -> Vec<(&str, String)> {
        painted.iter().map(|p| (p.d.as_str(), p.colour.rgb().to_string())).collect()
    }
}

/// Where a painted path is drawn in from: along the line a stroke follows, or across the box a fill covers.
#[derive(Debug, Clone)]
enum Trail {
    /// A stroke's centreline as path data, and its weight.
    Line { centre: String, weight: f64 },
    /// A fill's bounding box, a little larger than the fill.
    Area { x: f64, y: f64, width: f64, height: f64 },
}

impl Trail {
    /// The centreline as the pen drew it, every third point and the last.
    fn line(points: &[Point], weight: f64) -> Self {
        let last = points.len().saturating_sub(1);
        let centre: String = points
            .iter()
            .enumerate()
            .filter(|(n, _)| n % 3 == 0 || *n == last)
            .map(|(n, at)| format!("{}{:.1} {:.1}", if n == 0 { 'M' } else { 'L' }, at.x, at.y))
            .collect::<Vec<String>>()
            .concat();
        Self::Line { centre, weight }
    }

    /// The box round `corners`, 4 px larger on every side.
    fn area(corners: &[Point]) -> Self {
        let fold = |(low, high): (f64, f64), at: f64| (low.min(at), high.max(at));
        let (left, right) = corners.iter().map(|p| p.x).fold((f64::MAX, f64::MIN), fold);
        let (top, bottom) = corners.iter().map(|p| p.y).fold((f64::MAX, f64::MIN), fold);
        Self::Area { x: left - 4.0, y: top - 4.0, width: right - left + 8.0, height: bottom - top + 8.0 }
    }
}

/// A drawing painted: its fills under its ink. Its `Display` is the SVG file.
struct Picture {
    size: Size,
    stretch: bool,
    reveal: Option<Reveal>,
    fills: Vec<Painted>,
    strokes: Vec<Painted>,
    words: Vec<Words>,
}

/// A caption resolved: its colour is a value and its letters are in its subset.
struct Words {
    at: Point,
    size: f64,
    face: Face,
    colour: Colour,
    tracking: i32,
    say: String,
}

impl Words {
    /// The `@font-face` rule that brings the face.
    fn rule(face: Face) -> String {
        format!(
            r#"@font-face{{font-family:"Gaegu";font-weight:{};src:url(data:font/ttf;base64,{}) format("truetype")}}"#,
            face.weight(),
            Base64(face.bytes())
        )
    }
}

impl fmt::Display for Words {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            out,
            r#"<text x="{}" y="{}" font-family="Gaegu" font-weight="{}" font-size="{}" letter-spacing="{}em" word-spacing="-0.16em" fill="{}">{}</text>"#,
            self.at.x,
            self.at.y,
            self.face.weight(),
            self.size,
            f64::from(self.tracking) / 1000.0,
            self.colour.rgb(),
            self.say
        )
    }
}

impl Picture {
    /// The `<style>` of the faces the words use, and the words, to follow the drawing.
    fn lettering(&self) -> (String, String) {
        let mut faces: Vec<Face> = Vec::new();
        for words in &self.words {
            if !faces.iter().any(|face| face.weight() == words.face.weight()) {
                faces.push(words.face);
            }
        }
        let rules: String = faces.into_iter().map(Words::rule).collect::<Vec<String>>().concat();
        let style = if rules.is_empty() { String::new() } else { format!("<style>{rules}</style>") };
        (style, self.words.iter().map(ToString::to_string).collect::<Vec<String>>().concat())
    }

    /// The style of a drawing that draws itself in: each stroke revealed along its centreline in
    /// four steps, each fill swiped in from the left in five, in the order of the drawing. All of
    /// it is inside the rule for `no-preference`, so the masks show the finished drawing to a
    /// reader who asks for no motion and wherever no style loads. The last step before the end
    /// already shows everything (a dash longer than the line, a scale past the box), so a
    /// browser that never delivers the final frame of an image's animation still shows it whole.
    fn style(&self, reveal: Reveal) -> String {
        let (stroke, swipe) = (Reveal::STROKE, Reveal::SWIPE);
        let strokes: String = (0..self.strokes.len())
            .map(|n| format!(".d{n}{{animation-delay:{}ms}}", reveal.stroke(n)))
            .collect::<Vec<String>>()
            .concat();
        // The swipe scales from the left edge of its fill, named in user units: a browser that does
        // not take `transform-box` inside a mask scales about the origin of the drawing instead,
        // which shifts every fill right by a quarter of its distance from the left edge and
        // leaves the right ones with none (decision 0364).
        let fills: String = self
            .fills
            .iter()
            .enumerate()
            .map(|(n, fill)| {
                let origin = match &fill.trail {
                    Trail::Area { x, y, height, .. } => format!("{x:.1}px {:.1}px", y + height / 2.0),
                    Trail::Line { .. } => String::from("0 0"),
                };
                format!(".e{n}{{animation-delay:{}ms;transform-origin:{origin}}}", reveal.fill(self.strokes.len(), n))
            })
            .collect::<Vec<String>>()
            .concat();
        format!(
            "@media (prefers-reduced-motion:no-preference){{\
             .reveal{{stroke-dasharray:1.4 1.4;stroke-dashoffset:1.4;animation:reveal {stroke}ms steps(4,end) both}}\
             .swipe{{animation:swipe {swipe}ms steps(5,end) both}}\
             @keyframes reveal{{to{{stroke-dashoffset:0}}}}@keyframes swipe{{from{{transform:scaleX(0)}}to{{transform:scaleX(1.25)}}}}\
             {strokes}{fills}}}"
        )
    }

    /// The masks of a drawing that draws itself in, one per stroke and one per fill.
    fn masks(&self) -> String {
        let Size([w, h]) = self.size;
        let region = format!(r#"maskUnits="userSpaceOnUse" x="-20" y="-20" width="{}" height="{}""#, w + 40, h + 40);
        let strokes = self.strokes.iter().enumerate().filter_map(|(n, stroke)| match &stroke.trail {
            Trail::Line { centre, weight } => Some(format!(
                r##"<mask id="r{n}" {region}><path class="reveal d{n}" d="{centre}" pathLength="1" fill="none" stroke="#fff" stroke-width="{}" stroke-linecap="round" stroke-linejoin="round"/></mask>"##,
                weight * 3.0 + 8.0
            )),
            Trail::Area { .. } => None,
        });
        let fills = self.fills.iter().enumerate().filter_map(|(n, fill)| match &fill.trail {
            Trail::Area { x, y, width, height } => Some(format!(
                r##"<mask id="s{n}" {region}><rect class="swipe e{n}" x="{x:.1}" y="{y:.1}" width="{width:.1}" height="{height:.1}" fill="#fff"/></mask>"##
            )),
            Trail::Line { .. } => None,
        });
        strokes.chain(fills).collect()
    }

    /// The SVG of a drawing that draws itself in.
    fn moving(&self, reveal: Reveal) -> String {
        let Size([w, h]) = self.size;
        let fit = if self.stretch { r#" preserveAspectRatio="none""# } else { "" };
        let fills: String = Painted::shown(&self.fills)
            .iter()
            .enumerate()
            .map(|(n, (d, colour))| format!(r#"<path d="{d}" fill="{colour}" mask="url(#s{n})"/>"#))
            .collect::<Vec<String>>()
            .concat();
        let strokes: String = Painted::shown(&self.strokes)
            .iter()
            .enumerate()
            .map(|(n, (d, colour))| {
                format!(r#"<path d="{d}" fill="{colour}" shape-rendering="crispEdges" mask="url(#r{n})"/>"#)
            })
            .collect::<Vec<String>>()
            .concat();
        let (faces, words) = self.lettering();
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{}" width="{w}" height="{h}"{fit}><style>{}</style>{faces}<defs>{}</defs>{fills}{strokes}{words}</svg>"#,
            self.size.view(),
            self.style(reveal),
            self.masks()
        )
    }
}

impl fmt::Display for Picture {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(reveal) = self.reveal {
            return writeln!(out, "{}", self.moving(reveal));
        }
        let Size([w, h]) = self.size;
        let fit = if self.stretch { r#" preserveAspectRatio="none""# } else { "" };
        let fills: String = Painted::shown(&self.fills)
            .iter()
            .map(|(d, colour)| format!(r#"<path d="{d}" fill="{colour}"/>"#))
            .collect::<Vec<String>>()
            .concat();
        let strokes: String = Painted::shown(&self.strokes)
            .iter()
            .map(|(d, colour)| format!(r#"<path d="{d}" fill="{colour}" shape-rendering="crispEdges"/>"#))
            .collect::<Vec<String>>()
            .concat();
        let (faces, words) = self.lettering();
        writeln!(
            out,
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{}" width="{w}" height="{h}"{fit}>{faces}{fills}{strokes}{words}</svg>"#,
            self.size.view()
        )
    }
}

/// A patch of one paint-box colour for the stylesheets to lay as a nine-slice, its edges repeated
/// (decision 0361): the ragged patch a bucket fill leaves, drawn by the pen at build time so a box
/// of any size has a painted edge and no script draws it. Two hands, so neighbours do not match.
#[derive(Debug, Clone, Copy)]
struct Patch {
    colour: Colour,
    hand: u8,
}

impl Patch {
    /// Where the files are written: the marks of the doodle theme.
    const FOLDER: &'static str = "crates/runtime/plugin/theme/doodle/assets/marks";
    /// The colours a page fills with.
    const COLOURS: [Colour; 4] = [Colour::Bucket, Colour::Sky, Colour::Mint, Colour::Pink];
    /// How many hands draw each colour.
    const HANDS: u8 = 2;

    /// The file it is written to.
    fn file(self) -> String {
        format!("patch-{}-{}.svg", self.colour.name(), self.hand)
    }
}

impl fmt::Display for Patch {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut chance = Mulberry::from(Seed::of("patch").and(self.colour.name()).and(self.hand));
        let paths = Swatch.draw(&Hand::default(), &Swatch::marker(), &mut chance);
        let (width, height) = (Swatch::WIDTH, Swatch::HEIGHT);
        write!(
            out,
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" width="{width}" height="{height}" preserveAspectRatio="none">"#
        )?;
        for path in &paths {
            write!(out, r#"<path d="{path}" fill="{}"/>"#, self.colour.rgb())?;
        }
        writeln!(out, "</svg>")
    }
}
