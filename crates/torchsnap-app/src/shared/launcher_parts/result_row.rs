// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One row of the launcher's result list: the kit's list entry, drawn by
//! the renderer as a gadget's list rows are, inside an element that is
//! the row's option in the results list box and takes its pointer.
//!
//! The launcher keeps the selection, the keys and the focus, which stays
//! in the search field: the entry is drawn without stops and with no
//! actions, so it neither takes the focus nor runs anything on a click.
//! The outer element's handlers do that for the launcher.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    App, ClickEvent, Corners, InteractiveElement, IntoElement, MouseMoveEvent, ParentElement,
    Pixels, RenderImage, RenderOnce, SharedString, StatefulInteractiveElement, Window, div,
};
use torchsnap_ui::a11y::{Accessible, Role};
use torchsnap_ui::primitive::{ActionableState, Picture, TreeElement, TreeOwner};
use torchsnap_ui::text::time_format::{Now, SystemClock, TimeSource};
use torchsnap_ui::traits::Selectable as _;
use torchsnap_ui_kit::Icon;
use torchsnap_ui_kit::components::{EntrySize, ListEntry, Subtitle, list_entry};
use torchsnap_ui_kit::text::Line;

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type MouseMoveHandler = Box<dyn Fn(&MouseMoveEvent, &mut Window, &mut App)>;

/// What a result row draws in its icon box.
#[derive(Debug, Clone, PartialEq)]
pub enum RowIcon {
    Hero(String),
    Emoji(String),
    /// A one-colour SVG file, drawn in the text colour.
    Template(PathBuf),
    /// A decoded picture. While there is none the box shows the placeholder
    /// of a picture on its way.
    Picture(Option<Arc<RenderImage>>),
}

impl RowIcon {
    /// The kit's icon of the row's entry. A template or a picture is the
    /// owner's to hand out ([`RowOwner`]): the kit asks the owner for any
    /// icon that is no Heroicon or emoji, and the text names nothing.
    fn kit(&self) -> Icon {
        match self {
            Self::Hero(name) => Icon::HeroIcon(name.clone()),
            Self::Emoji(emoji) => Icon::Emoji(emoji.clone()),
            Self::Template(_) | Self::Picture(_) => Icon::AssetIcon(String::new()),
        }
    }
}

#[derive(IntoElement)]
pub struct ResultRow {
    /// Names the row's element and its tree among the rows of a window.
    id: SharedString,
    title: String,
    subtitle: Option<String>,
    /// UTF-16 offsets into `title`, as the host sends them.
    title_highlights: Vec<u32>,
    /// UTF-16 offsets into `subtitle`.
    subtitle_highlights: Vec<u32>,
    icon: Option<RowIcon>,
    selected: bool,
    /// The curve of the card's corners the row stands in, if any.
    corners: Corners<Pixels>,
    on_click: Option<ClickHandler>,
    on_mouse_move: Option<MouseMoveHandler>,
}

impl ResultRow {
    /// A row's height, the same with and without a subtitle, so the
    /// launcher places and pages its rows by multiplication.
    pub const HEIGHT: f32 = EntrySize::Single.height();

    /// `id` must differ between the rows of a window, since it keys their
    /// hover and click state.
    pub fn new(id: impl Into<SharedString>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            subtitle: None,
            title_highlights: Vec::new(),
            subtitle_highlights: Vec::new(),
            icon: None,
            selected: false,
            corners: Corners::default(),
            on_click: None,
            on_mouse_move: None,
        }
    }

    #[must_use]
    pub fn subtitle(mut self, subtitle: impl Into<String>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    /// The UTF-16 offsets of the title's characters to highlight, such as
    /// the query's matches.
    #[must_use]
    pub fn title_highlights(mut self, offsets: Vec<u32>) -> Self {
        self.title_highlights = offsets;
        self
    }

    /// The UTF-16 offsets of the subtitle's characters to highlight.
    #[must_use]
    pub fn subtitle_highlights(mut self, offsets: Vec<u32>) -> Self {
        self.subtitle_highlights = offsets;
        self
    }

    #[must_use]
    pub fn icon(mut self, icon: RowIcon) -> Self {
        self.icon = Some(icon);
        self
    }

    #[must_use]
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Rounds the row's selection fill and accent bar to `corners`, the
    /// inner curve of the card corners the row stands in. GPUI clips the
    /// card with a rectangle, so a selected row at a corner would paint
    /// square over the curve.
    #[must_use]
    pub fn corners(mut self, corners: Corners<Pixels>) -> Self {
        self.corners = corners;
        self
    }

    #[must_use]
    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }

    /// Runs for every mouse move over the row. GPUI reports no hover
    /// change between a key press and the next mouse move, so a view that
    /// selects rows under the pointer listens here.
    #[must_use]
    pub fn on_mouse_move(
        mut self,
        handler: impl Fn(&MouseMoveEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_mouse_move = Some(Box::new(handler));
        self
    }

    /// The row's option in the results list box. The renderer gives the
    /// entry's texts no accessibility node, so the label spells out both
    /// lines.
    fn accessible(&self) -> Accessible {
        let label = match &self.subtitle {
            Some(subtitle) => format!("{}, {subtitle}", self.title),
            None => self.title.clone(),
        };
        Accessible::labelled(Role::ListBoxOption, label).selected(self.selected)
    }

    /// The kit's entry the row draws. The texts are cleaned and cut as a
    /// gadget's line is; the highlights keep their offsets.
    fn entry(&self) -> ListEntry<String> {
        ListEntry {
            icon: self.icon.as_ref().map(RowIcon::kit),
            subtitle: self
                .subtitle
                .as_deref()
                .map(|subtitle| Subtitle::Text(Line::sanitized(subtitle))),
            title_highlights: self.title_highlights.clone(),
            subtitle_highlights: self.subtitle_highlights.clone(),
            ..ListEntry::new(self.id.as_ref(), Line::sanitized(&self.title))
        }
    }
}

impl RenderOnce for ResultRow {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let tree = TreeElement::new(
            self.id.clone(),
            Arc::new(list_entry(self.entry())),
            Rc::new(RowOwner {
                selected: self.selected,
                icon: self.icon.clone(),
            }) as Rc<dyn TreeOwner<String>>,
        )
        .no_stops()
        .in_corners(self.corners);
        let mut row = self.accessible().apply(div().id(self.id));
        if let Some(handler) = self.on_mouse_move {
            row = row.on_mouse_move(handler);
        }
        if let Some(handler) = self.on_click {
            row = row.on_click(handler);
        }
        row.child(tree)
    }
}

/// The owner of a row's tree: it draws the row selected when the launcher
/// selected it and hands out the row's picture or template icon. The entry has no actions
/// and no stops, so nothing in it runs, dismisses or points for the owner.
struct RowOwner {
    selected: bool,
    icon: Option<RowIcon>,
}

impl TreeOwner<String> for RowOwner {
    fn actionable_state(&self, _: &str) -> ActionableState {
        ActionableState {
            selected: self.selected,
            ..ActionableState::default()
        }
    }

    /// The entry holds one icon, so the row's picture is that icon's, on
    /// its way until the launcher has it decoded.
    fn icon_image(&self, _: &Icon, _: f32) -> Picture {
        match &self.icon {
            Some(RowIcon::Picture(Some(image))) => Picture::Ready(image.clone()),
            _ => Picture::Loading,
        }
    }

    fn template_icon(&self, _: &Icon) -> Option<PathBuf> {
        match &self.icon {
            Some(RowIcon::Template(svg)) => Some(svg.clone()),
            _ => None,
        }
    }

    fn now(&self) -> Now {
        SystemClock.now()
    }
}

#[cfg(test)]
#[path = "result_row_tests.rs"]
mod tests;
