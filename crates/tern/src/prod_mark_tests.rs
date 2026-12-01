//! The `PROD` badge's colours: the theme's rule for text on a fill, held on the danger colour.

use crate::theme::surface::{Fill, Ground, Surface, Text};
use crate::theme::{Theme, contrast_ratio};
use gpui::Hsla;

fn rgb(c: Hsla) -> u32 {
    let c = gpui::Rgba::from(c);
    let ch = |v: f32| (v * 255.0).round() as u32;
    ch(c.r) << 16 | ch(c.g) << 8 | ch(c.b)
}

const BADGE: Surface = Surface::on(Ground::Window, Fill::Danger);

fn ratio(t: &Theme) -> f32 {
    contrast_ratio(rgb(t.text_on(Text::OnDanger, BADGE)), rgb(t.fill(BADGE)))
}

#[test]
fn the_badge_is_solid_danger_with_white_text_in_light_and_near_black_in_dark() {
    let light = Theme::zeron_light();
    assert_eq!(rgb(light.fill(BADGE)), rgb(light.danger));
    assert_eq!(rgb(light.text_on(Text::OnDanger, BADGE)), 0xff_ffff);
    assert!((ratio(&light) - 4.83).abs() < 0.01, "{}", ratio(&light));

    let dark = Theme::zeron_dark();
    assert_eq!(rgb(dark.fill(BADGE)), rgb(dark.danger));
    assert_eq!(rgb(dark.text_on(Text::OnDanger, BADGE)), 0x0d_0d0d);
    assert!((ratio(&dark) - 7.03).abs() < 0.01, "{}", ratio(&dark));
}

#[test]
fn the_badge_is_listed_so_the_contrast_walk_checks_it() {
    assert!(Surface::all().any(|s| s == BADGE && s.texts() == [Text::OnDanger]));
    // Solid: no wash is ever laid over it.
    assert!(Surface::all().all(|s| s.fill != Fill::Danger || s.wash.is_none()));
}

mod rule {
    //! What makes a Host prod. `host_description_tests.rs` already holds a tag, the group, the
    //! case, `preprod` and `prod-eu` as tags, and a Saved connection named `prod`; these are the
    //! cases it lacks.
    use crate::connections::Connection;
    use crate::host_description::{HostDescription, marks_prod};

    #[test]
    fn only_a_whole_word_counts_whichever_of_group_and_tags_holds_it() {
        let tags = |words: &[&str]| words.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>();
        assert!(!marks_prod(Some("preprod"), &tags(&["eu"])));
        assert!(!marks_prod(Some("production-eu"), &[]));
        assert!(!marks_prod(None, &tags(&["non-prod", "product"])));
        assert!(marks_prod(Some("PrOd"), &tags(&["eu"])));
        assert!(marks_prod(Some("eu"), &tags(&["PRODUCTION"])));
    }

    #[test]
    fn a_name_never_makes_a_host_prod_nor_does_a_host_with_no_saved_connection() {
        let saved = Connection {
            name: "production".into(),
            host: "10.0.0.5".into(),
            port: 22,
            user: "deploy".into(),
            ..Connection::default()
        };
        assert!(!HostDescription::saved(&saved, None).prod);
        // A Host only in `~/.ssh/config` is described from its name and address: no group, no
        // tags to read.
        for name in ["production", "prod", "preprod"] {
            assert!(!HostDescription::unsaved(name, None, "10.0.0.5", 22, None).prod);
        }
    }
}
