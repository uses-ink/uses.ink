//! `ink:theme-doodle`: the quiet page wearing the doodle look. Its palette, faces and sizes come
//! from `crates/core/token/token.toml`, its stylesheet, faces and drawn marks are files of the
//! theme (`notebook`), and `layout = "panels"` arranges a page of panels, which is how the
//! landing page is made (decisions 0180, 0181 and 0360).
//!
//! It is not a second theme written beside the quiet one: [`Doodle`] is
//! [`theme_quiet::Quiet`] dressed with [`Tokens`], which implement [`theme_quiet::Dress`]. The
//! page, its navigation, its code and its stylesheet are the quiet theme's; the doodle theme
//! links its own stylesheets after them and changes the few places the dress hooks name.

mod notebook;
mod panels;
mod tokens;
mod voice;

pub use theme_quiet::{Declared, Dress, Navigation, Refused};
pub use tokens::{Flow, Tokens};

/// The theme, highlighting code through `H`, the host's capability.
pub type Doodle<H> = theme_quiet::Quiet<H, Tokens>;

#[cfg(test)]
mod test {
    use std::path::Path;

    use super::{Dress as _, Tokens};

    #[test]
    fn the_identity_holds_every_source_file_of_the_theme() {
        let mut found = 0;
        for entry in std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("src")).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|extension| extension == "rs") {
                assert!(Tokens::sources().contains(&std::fs::read(&path).unwrap().as_slice()), "{}", path.display());
                found += 1;
            }
        }
        assert_eq!(found, Tokens::sources().len(), "a source file is listed twice");
    }
}
