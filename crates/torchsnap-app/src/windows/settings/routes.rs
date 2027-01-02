// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The routing table: which element a [`Destination`] shows. Each
//! destination's page lives in its module under `pages/`; the host's
//! Appearance, Frecency and Website Metadata pages are declared as data
//! in `pages::host_pages`.

use gpui::{AnyElement, Context, IntoElement, ParentElement, SharedString, Window};

use super::components::page_frame::SettingsPage;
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

/// A page of the host's own: its title, then the declared page.
fn host_page(
    title: &str,
    page: HostPage,
    window: &mut Window,
    cx: &mut Context<Settings>,
) -> AnyElement {
    SettingsPage::new(
        SharedString::from(format!("page-title-{title}")),
        title.to_owned(),
    )
    .child(host_pages::page_view(page, window, cx))
    .into_any_element()
}

#[cfg(test)]
#[path = "routes_tests.rs"]
mod tests;
