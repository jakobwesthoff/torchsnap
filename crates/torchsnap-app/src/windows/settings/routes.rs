// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The routing table: which element a [`Destination`] shows. Each
//! destination's page lives in its module under `pages/`; the host's
//! Appearance, Frecency and Website Metadata pages are declared as data
//! in `pages::host_pages`.

use gpui::{
    AnyElement, App, Context, Div, ElementId, FontWeight, IntoElement, ParentElement, SharedString,
    Stateful, Styled, Window, div, px,
};
use torchsnap_ui::{a11y_text, theme};

use super::pages::host_pages::{self, HostPage};
use super::{Destination, Settings, pages};

/// The page `destination` shows.
pub fn page(
    destination: &Destination,
    window: &mut Window,
    cx: &mut Context<Settings>,
) -> AnyElement {
    match destination {
        Destination::General => pages::general::render(window, cx),
        Destination::Gadgets => pages::gadgets::render(window, cx),
        Destination::Appearance => host_page("Appearance", HostPage::Appearance, window, cx),
        Destination::Frecency => host_page("Frecency", HostPage::Frecency, window, cx),
        Destination::WebsiteMetadata => {
            host_page("Website Metadata", HostPage::WebsiteMetadata, window, cx)
        }
        Destination::Developer => pages::developer::render(window, cx),
        Destination::Gadget(id) => pages::gadget::render(id, window, cx),
    }
}

/// The title line of a page: a level 1 heading that screen readers list
/// and that names the page. `id` is unique per page, as only one page is
/// shown at a time.
pub(super) fn heading(
    id: impl Into<ElementId>,
    title: impl Into<SharedString>,
    cx: &App,
) -> Stateful<Div> {
    a11y_text::heading(id, 1, title)
        .text_size(px(20.))
        .line_height(px(28.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme::palette(cx).text_primary)
}

/// A page of the host's own: its title, then the declared page.
fn host_page(
    title: &str,
    page: HostPage,
    window: &mut Window,
    cx: &mut Context<Settings>,
) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(heading(
            SharedString::from(format!("page-title-{title}")),
            title.to_owned(),
            cx,
        ))
        .child(host_pages::page_view(page, window, cx))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use gpui::{AppContext as _, Modifiers, TestAppContext, VisualTestContext};
    use serde_json::json;
    use torchsnap_core::settings::page::{Item, Section as PageSection, SettingsPage};
    use torchsnap_platform::Platform;

    use super::*;
    use crate::app_state::{AppState, Models};
    use crate::models::launcher_session::LauncherSession;
    use crate::ports::gadgets::GadgetDescription;
    use crate::shell::registry;
    use crate::shell::spec::OpenRequest;
    use crate::test_support::gadgets::{FakeGadgets, gadgets_model, native};
    use crate::test_support::settings::{FakeSettings, settings_model};

    #[gpui::test]
    fn a_page_title_is_a_level_one_heading_named_after_the_page(cx: &mut TestAppContext) {
        use gpui::{Element as _, Role, accesskit::Node};
        let title = cx.update(|cx| heading("page-title-General", "General", cx));
        assert_eq!(title.a11y_role(), Some(Role::Heading));
        let mut node = Node::new(Role::Heading);
        title.write_a11y_info(&mut node);
        assert_eq!(node.label(), Some("General"));
        assert_eq!(node.level(), Some(1));
    }

    /// The app state over fakes, with `calculator` declaring a page of
    /// one switch and a stats block, and `bangs` declaring none.
    fn app(cx: &mut TestAppContext) -> (Arc<FakeSettings>, Arc<FakeGadgets>) {
        let page = SettingsPage {
            sections: vec![PageSection {
                title: None,
                items: vec![
                    Item::Toggle {
                        key: "scientific".to_owned(),
                        label: "Scientific mode".to_owned(),
                        description: None,
                        enabled_when: Vec::new(),
                    },
                    Item::Stats {
                        label: None,
                        source: "settings_stats".to_owned(),
                        refresh: false,
                    },
                ],
            }],
        };
        let declaring = GadgetDescription {
            settings_page: Some(page),
            ..native("calculator", "Calculator")
        };
        let fake = FakeGadgets::new(vec![declaring, native("bangs", "Bangs")]);
        let store = FakeSettings::new([]);
        cx.update(|cx| {
            let settings = settings_model(store.clone(), cx);
            let gadgets = gadgets_model(fake.clone(), settings.clone(), cx);
            let launcher_session = cx.new(|_| LauncherSession::default());
            let mut state = AppState::new(Platform::unsupported());
            state.models = Some(Models {
                settings,
                gadgets,
                launcher_session,
            });
            cx.set_global(state);
            crate::test_support::maintenance::install_fake(cx);
            super::super::init(cx);
        });
        (store, fake)
    }

    fn open_at(
        cx: &mut TestAppContext,
        section: &str,
    ) -> (gpui::WindowHandle<Settings>, VisualTestContext) {
        let request = OpenRequest::Settings {
            section: Some(section.to_owned()),
        };
        cx.update(|cx| registry::open(request, cx)).expect("opens");
        let handle = cx
            .update(|cx| registry::window_handle::<Settings>(cx))
            .expect("the window is open");
        let visual = VisualTestContext::from_window(handle.into(), cx);
        visual.run_until_parked();
        (handle, visual)
    }

    #[gpui::test]
    fn a_gadget_that_declares_a_page_shows_it(cx: &mut TestAppContext) {
        let (store, _) = app(cx);
        let (_, mut cx) = open_at(cx, "calculator");
        let bounds = cx
            .debug_bounds("control-0-0")
            .expect("the declared switch is drawn");
        cx.simulate_click(bounds.center(), Modifiers::none());
        cx.run_until_parked();
        // The settings model holds the value at once; the store gets it
        // after the quiet period.
        cx.executor()
            .advance_clock(crate::models::settings::QUIET_PERIOD);
        cx.run_until_parked();
        assert_eq!(
            store.stored("gadgets.calculator.scientific"),
            Some(json!(true))
        );
    }

    #[gpui::test]
    fn the_host_pages_show_their_declared_pages(cx: &mut TestAppContext) {
        app(cx);
        // The first control of each page that has one, and the refresh
        // button of the statistics block where there is one.
        for (section, selector) in [
            ("appearance", "segment-0"),
            ("frecency", "refresh-1-0"),
            ("website-metadata", "refresh-2-0"),
        ] {
            let (_, mut visual) = open_at(cx, section);
            assert!(
                visual.debug_bounds(selector).is_some(),
                "{section} shows {selector}"
            );
        }
    }

    #[gpui::test]
    fn the_developer_page_opens_by_its_id(cx: &mut TestAppContext) {
        app(cx);
        let (_, mut visual) = open_at(cx, "developer");
        assert!(visual.debug_bounds("developer-log-level").is_some());
        assert!(visual.debug_bounds("developer-control-api").is_some());
    }

    #[gpui::test]
    fn a_gadget_without_a_page_keeps_the_placeholder(cx: &mut TestAppContext) {
        app(cx);
        let (_, mut cx) = open_at(cx, "bangs");
        assert!(cx.debug_bounds("control-0-0").is_none());
    }

    #[gpui::test]
    fn leaving_the_page_cancels_what_it_started(cx: &mut TestAppContext) {
        let (_, gadgets) = app(cx);
        let release = gadgets.hold_message("calculator", "settings_stats");
        let (handle, mut cx) = open_at(cx, "calculator");
        assert!(!release.is_canceled(), "the stats load waits");

        handle
            .update(&mut cx, |settings, _, cx| {
                settings.select(Destination::Frecency, cx);
            })
            .expect("the window is open");
        cx.run_until_parked();
        // Window state that no frame used is dropped when the frame ends.
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        assert!(release.is_canceled(), "the page's view went with the page");
    }
}
