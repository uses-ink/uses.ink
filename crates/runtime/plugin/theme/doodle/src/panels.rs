//! A page of panels (`layout = "panels"`, decision 0181): the blocks between two rules are a
//! section, the first the hero; the blocks after the last rule are the foot, when a rule is
//! there. A first paragraph of only links is the navigation, written before the hero.

use model::highlight::Highlight;
use model::{Block, Inline, Visit as _};
use theme_quiet::Writer;
use unspliced::{HERE, html};

use crate::notebook::hand;
use crate::tokens::Tokens;

/// How a page of panels opens: with the links of its own navigation, or with its first panel.
pub(crate) struct Opening;

impl Opening {
    /// The links a page of panels opens with: a first paragraph that is nothing but links, which
    /// is the page's own navigation (anchors of its panels, or places it points to), and the
    /// blocks after it.
    pub(crate) fn links(blocks: &[Block]) -> (Option<&Block>, &[Block]) {
        match blocks.split_first() {
            Some((first @ Block::Paragraph(inlines), rest))
                if inlines.iter().any(|inline| matches!(inline, Inline::Link { .. }))
                    && inlines.iter().all(|inline| match inline {
                        Inline::Link { .. } | Inline::SoftBreak => true,
                        Inline::Text(text) => text.trim().is_empty(),
                        _ => false,
                    }) =>
            {
                (Some(first), rest)
            }
            _ => (None, blocks),
        }
    }
}

/// The arrangement of a page of panels.
pub(crate) struct Panels;

impl Panels {
    /// Writes `blocks` as the navigation, the panels and the foot.
    pub(crate) fn arrange<H: Highlight, R: engine::Sink + ?Sized>(
        writer: &mut Writer<'_, H, R, Tokens>,
        blocks: &[Block],
    ) {
        let (links, blocks) = Opening::links(blocks);
        if let Some(links) = links {
            writer.wrap(html! { nav.hand::NAV aria-label="Site" { (HERE) } }, |nav| nav.block(links));
        }
        let mut parts: Vec<&[Block]> = blocks.split(|block| matches!(block, Block::Rule)).collect();
        let foot = if parts.len() > 1 { parts.pop() } else { None };
        for (at, part) in parts.into_iter().enumerate() {
            let hero = (at == 0).then_some(hand::HERO);
            writer.wrap(html! { section.hand::PANEL class=(hero) { (HERE) } }, |section| section.blocks(part));
        }
        if let Some(foot) = foot {
            writer.wrap(html! { footer.hand::END { (HERE) } }, |end| end.blocks(foot));
        }
    }
}
