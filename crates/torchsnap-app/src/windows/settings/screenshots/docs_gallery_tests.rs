// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::super::docs_review::{fresh_install, replacing_install};
use super::*;

// =========================================================
// The window's height
// =========================================================

#[test]
fn a_page_that_fits_is_drawn_once() {
    let mut heights = Vec::new();

    let drawn = fit(640.0, |height| {
        heights.push(height);
        ("picture", 0.0)
    });

    assert_eq!(drawn, "picture");
    assert_eq!(heights, [640.0]);
}

#[test]
fn a_page_taller_than_the_window_grows_it_by_the_overflow() {
    let mut heights = Vec::new();

    let drawn = fit(640.0, |height| {
        heights.push(height);
        (height, (700.4 - height).max(0.0))
    });

    // The overflow of 60.4 points rounds up, so the second draw has room.
    assert_eq!(heights, [640.0, 701.0]);
    assert_eq!(drawn, 701.0, "the picture is the one that fits");
}

#[test]
#[should_panic(expected = "the page still scrolls at 1000 points after 4 draws")]
fn a_page_that_never_fits_fails_instead_of_drawing_a_cut_off_window() {
    fit(640.0, |_| ((), 120.0));
}

// =========================================================
// The history
// =========================================================

#[test]
fn the_history_has_the_events_and_items_of_the_usage_table() {
    let stores = MaintenanceStores::new();

    usage_history(&stores);

    let stats = stores.frecency.stats().expect("the store answers");
    assert_eq!(
        stats.total_events,
        USAGE
            .iter()
            .map(|(_, events, _)| u64::from(*events))
            .sum::<u64>()
    );
    assert_eq!(
        stats.unique_items,
        USAGE
            .iter()
            .map(|(_, _, items)| u64::from(*items))
            .sum::<u64>(),
        "the items of two gadgets are two items"
    );
    let oldest = stats.oldest_event.expect("the history has events");
    assert_eq!(
        (NOW_MS - oldest) / DAY_MS,
        OLDEST_EVENT_DAYS,
        "the oldest event is on the last day"
    );
    assert_eq!(
        stats.events_by_gadget.get(&gid("app-launcher")),
        Some(&38),
        "the busiest gadget"
    );
}

#[test]
fn the_history_holds_a_cache_of_domains_and_favicons() {
    let stores = MaintenanceStores::new();

    usage_history(&stores);

    let cache = stores.metadata.stats();
    assert_eq!(cache.entry_count, 46);
    assert_eq!(cache.favicon_bytes, 190 * 1024);
}

// =========================================================
// The pictures
// =========================================================

/// The height the picture of `window` has in the light appearance, in
/// pixels of the window (two to a point).
fn picture_height(window: DocsWindow) -> u32 {
    docs_window(WindowAppearance::Light, window).height()
}

#[test]
fn an_open_permission_list_makes_the_gadgets_picture_taller() {
    let closed = picture_height(DocsWindow {
        width: GADGET_LIST_WIDTH,
        ..DocsWindow::page("gadgets")
    });
    let open = picture_height(DocsWindow {
        open_permissions: &["zerotier"],
        width: GADGET_LIST_WIDTH,
        ..DocsWindow::page("gadgets")
    });

    assert!(open > closed, "{open} is not taller than {closed}");
}

#[test]
fn gadgets_that_install_on_restart_add_their_rows_and_the_restart_bar() {
    let finished = picture_height(DocsWindow {
        width: GADGET_LIST_WIDTH,
        ..DocsWindow::page("gadgets")
    });
    let waiting = picture_height(DocsWindow {
        user_gadgets: &[],
        on_restart: &["zerotier", "template"],
        width: GADGET_LIST_WIDTH,
        ..DocsWindow::page("gadgets")
    });

    // Two rows of two lines, the bar, and ZeroTier's row gone from the
    // loaded ones: the page is taller than the finished install's.
    assert!(
        waiting > finished,
        "{waiting} is not taller than {finished}"
    );
}

#[test]
fn a_picture_shows_the_whole_review_where_the_app_scrolls_it() {
    let window = DocsWindow {
        user_gadgets: &[],
        width: GADGET_LIST_WIDTH,
        review: Some(fresh_install),
        ..DocsWindow::page("gadgets")
    };
    let (whole, _) = render(WindowAppearance::Light, window, 900.0);
    let (scrolled, _) = draw(WindowAppearance::Light, window, 900.0);

    let changed = whole
        .pixels()
        .zip(scrolled.pixels())
        .filter(|(a, b)| a != b)
        .count();
    assert!(
        changed > 10_000,
        "only {changed} pixels differ: the picture shows the app's scrolled review"
    );
}

#[test]
fn an_open_review_covers_the_page_with_its_dialog() {
    let without = docs_window(
        WindowAppearance::Light,
        DocsWindow {
            user_gadgets: &[],
            width: GADGET_LIST_WIDTH,
            ..DocsWindow::page("gadgets")
        },
    );
    let with = docs_window(
        WindowAppearance::Light,
        DocsWindow {
            user_gadgets: &[],
            width: GADGET_LIST_WIDTH,
            review: Some(fresh_install),
            ..DocsWindow::page("gadgets")
        },
    );

    assert_eq!(with.dimensions(), without.dimensions());
    let changed = with
        .pixels()
        .zip(without.pixels())
        .filter(|(a, b)| a != b)
        .count();
    assert!(
        changed > with.width() as usize * with.height() as usize / 2,
        "{changed} pixels differ: the page is not dimmed under the dialog"
    );
}

// =========================================================
// The docs gallery
// =========================================================

/// One picture of the docs site per test, so that `just docs-gallery` runs
/// them in parallel and a failure names the picture.
macro_rules! site_windows {
    ($($test:ident: $name:literal => $window:expr;)*) => {$(
        #[test]
        #[ignore = "writes the docs gallery pictures; `just docs-gallery` runs it"]
        fn $test() {
            write_site($name, $window);
        }
    )*};
}

site_windows! {
    docs_gallery_site_settings_general: "settings-general" => DocsWindow {
        stored: set_up_by_the_user,
        ..DocsWindow::page("general")
    };
    docs_gallery_site_settings_appearance: "settings-appearance" => DocsWindow::page("appearance");
    docs_gallery_site_settings_frecency: "settings-frecency" => DocsWindow {
        history: usage_history,
        ..DocsWindow::page("frecency")
    };
    docs_gallery_site_settings_website_metadata: "settings-website-metadata" => DocsWindow {
        history: usage_history,
        ..DocsWindow::page("website-metadata")
    };
    docs_gallery_site_settings_control_api: "settings-control-api" => DocsWindow::page("developer");
    docs_gallery_site_settings_gadgets: "settings-gadgets" => DocsWindow {
        open_permissions: &["zerotier"],
        width: GADGET_LIST_WIDTH,
        ..DocsWindow::page("gadgets")
    };
    docs_gallery_site_settings_gadgets_pending: "settings-gadgets-pending" => DocsWindow {
        user_gadgets: &[],
        on_restart: &["zerotier", "template"],
        width: GADGET_LIST_WIDTH,
        ..DocsWindow::page("gadgets")
    };
    docs_gallery_site_install_review: "install-review" => DocsWindow {
        user_gadgets: &[],
        width: GADGET_LIST_WIDTH,
        review: Some(fresh_install),
        ..DocsWindow::page("gadgets")
    };
    docs_gallery_site_install_review_replace: "install-review-replace" => DocsWindow {
        width: GADGET_LIST_WIDTH,
        review: Some(replacing_install),
        ..DocsWindow::page("gadgets")
    };
    docs_gallery_site_settings_calculator: "settings-calculator" => DocsWindow {
        gadget_stats: calculator_stats,
        ..DocsWindow::page("calculator")
    };
    docs_gallery_site_settings_bangs: "settings-bangs" => DocsWindow {
        gadget_stats: bangs_stats,
        ..DocsWindow::page("bangs")
    };
    docs_gallery_site_settings_clipboard: "settings-clipboard" => DocsWindow {
        gadget_stats: clipboard_stats,
        ..DocsWindow::page("clipboard-manager")
    };
}
