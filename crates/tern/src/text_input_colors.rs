//! A text field's colours: asked of the theme on the surface the field sits on, again at each
//! paint, so an open field follows an appearance change and keeps its surface.

use gpui::Hsla;

use crate::theme::{Surface, Theme};

/// Field colours, from tern's theme, and the surface they were asked on.
#[derive(Debug, Clone, Copy)]
pub struct InputColors {
    pub text: Hsla,
    pub placeholder: Hsla,
    pub cursor: Hsla,
    /// The selection's fill under the text: a wash the list names over the field's surface.
    pub selection: Hsla,
    /// What the field is drawn on.
    pub on: Surface,
}

/// The window's current palette, which the shell installs for its text fields.
#[derive(Debug, Clone, Copy)]
pub struct FieldTheme(pub Theme);

impl gpui::Global for FieldTheme {}

/// The colours to paint a field built with `built`: the current palette's on the field's own
/// surface, or the ones it was built with where no palette is installed.
pub(super) fn current(palette: Option<&FieldTheme>, built: InputColors) -> InputColors {
    palette.map_or(built, |p| p.0.input_colors_on(built.on))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::surface::{Fill, Ground};
    use crate::theme::tests::light;

    #[test]
    fn a_field_takes_the_current_palette_on_its_own_surface() {
        let on = Surface::on(Ground::Popup, Fill::Hover);
        let built = Theme::zeron_dark().input_colors_on(on);
        let shown = current(Some(&FieldTheme(light())), built);
        assert_eq!(shown.on, on);
        assert_eq!(shown.text, light().input_colors_on(on).text);
        assert_eq!(shown.placeholder, light().input_colors_on(on).placeholder);
        assert_eq!(current(None, built).text, built.text);
    }
}
