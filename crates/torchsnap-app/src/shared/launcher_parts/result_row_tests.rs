// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::TestAppContext;
use torchsnap_ui::test_support::laid_out_height;

use super::*;

#[test]
fn a_row_is_a_list_option_named_by_its_title_and_subtitle() {
    let row = ResultRow::new("row", "Safari")
        .subtitle("/Applications/Safari.app")
        .selected(true);
    assert_eq!(
        row.accessible(),
        Accessible::labelled(Role::ListBoxOption, "Safari, /Applications/Safari.app")
            .selected(true)
    );
    let plain = ResultRow::new("row", "Safari");
    assert_eq!(
        plain.accessible(),
        Accessible::labelled(Role::ListBoxOption, "Safari").selected(false)
    );
}

#[gpui::test]
fn a_row_is_56_points_high_with_and_without_a_subtitle(cx: &mut TestAppContext) {
    assert_eq!(ResultRow::HEIGHT, 56.0);
    let plain = laid_out_height(cx, || {
        ResultRow::new("row", "Safari")
            .icon(Icon::HeroIcon("globe-alt".into()), None)
            .into_any_element()
    });
    assert_eq!(plain, ResultRow::HEIGHT);
    let with_subtitle = laid_out_height(cx, || {
        ResultRow::new("row", "Safari")
            .subtitle("/Applications/Safari.app")
            .title_highlights(vec![0, 1])
            .icon(Icon::HeroIcon("globe-alt".into()), None)
            .selected(true)
            .into_any_element()
    });
    assert_eq!(with_subtitle, ResultRow::HEIGHT);
}

#[test]
fn a_highlight_keeps_its_utf16_offset_and_lands_after_an_emoji() {
    let entry = ResultRow::new("row", "🙂ab")
        .title_highlights(vec![2])
        .entry();
    assert_eq!(entry.title_highlights, [2]);
    // The emoji takes the first two UTF-16 units, so offset 2 is the "a".
    let units: Vec<u16> = entry.title.as_str().encode_utf16().collect();
    assert_eq!(String::from_utf16_lossy(&units[2..3]), "a");
}

#[test]
fn the_owner_draws_the_row_selected_and_gives_its_picture_for_its_icon() {
    let picture = Arc::new(RenderImage::new(vec![image::Frame::new(
        image::RgbaImage::new(1, 1),
    )]));
    let owner = RowOwner {
        selected: true,
        picture: Some(Arc::clone(&picture)),
    };
    assert!(owner.actionable_state("row/row").selected);
    let Picture::Ready(drawn) = owner.icon_image(&Icon::AssetIcon("app.png".into()), 28.0) else {
        panic!("the row's picture");
    };
    assert!(Arc::ptr_eq(&drawn, &picture));
}

#[test]
fn the_owner_gives_a_picture_the_launcher_has_not_decoded_as_on_its_way() {
    let owner = RowOwner {
        selected: false,
        picture: None,
    };
    assert!(matches!(
        owner.icon_image(&Icon::AssetIcon("app.png".into()), 28.0),
        Picture::Loading
    ));
}

#[test]
fn the_row_hands_out_a_template_icons_svg_and_nothing_for_others() {
    let owner = RowOwner {
        selected: false,
        picture: None,
    };
    let svg = std::path::Path::new("/usr/share/icons/Adwaita/symbolic/display-symbolic.svg");
    let template = Icon::AssetIcon(torchsnap_gadget_services::images::icons::template_icon_url(
        svg,
    ));
    assert_eq!(owner.template_icon(&template).as_deref(), Some(svg));
    assert_eq!(
        owner.template_icon(&Icon::AssetIcon("/cache/app.webp".into())),
        None
    );
}
