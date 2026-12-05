// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A gadget's view drawn from plain data: the validated tree, what the
//! host's matcher kept of its list, the selected stop and the scroll
//! position, the icons as the window's cache has them, and callbacks for
//! hover and click. It names no port and no model.
//!
//! The view stands top to bottom as the model crate lays it out: the
//! display nodes above, the inline, the nodes between, the list, the nodes
//! below and the status line.

mod collection;
mod content;
mod detail;
mod inline;
mod status;

use std::collections::HashMap;
use std::hash::Hash;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{AnyElement, App, ElementId, SharedString, Window, canvas, div, prelude::*, px};
use torchsnap_gadget_ui::filter::Filtered;
use torchsnap_gadget_ui::model::{
    ValidAccessory, ValidCollection, ValidItem, ValidNode, ValidView,
};
use torchsnap_gadget_ui::ui::geometry::{GridGeometry, LayoutGeometry};
use torchsnap_gadget_ui::ui::layout::GRID_INSET;
use torchsnap_gadget_ui::ui::layout::HOST;
use torchsnap_gadget_ui::ui::{Axis, IconSize};
use torchsnap_ui::a11y::{Accessible, Role};
use torchsnap_ui::controls::badge::Badge;
use torchsnap_ui::controls::time_label::{self, TimeSource};
use torchsnap_ui::layout::empty_state::EmptyState;
use torchsnap_ui::layout::split_pane::SplitPane;
use torchsnap_ui::list::placeholder::{PlaceholderCell, PlaceholderRow};
use torchsnap_ui::list::{
    GridCaption, GridCell, GridRow, ItemGrid, ListIcon, ListRow, RowHeight, SectionHeader,
};
use torchsnap_ui::scroll::VirtualList;
use torchsnap_ui::theme::Theme;
use torchsnap_ui::traits::Selectable as _;

#[cfg(test)]
pub use content::{FACT_CELL_GAP, FACT_CELL_WIDTH, FACT_ROW_GAP};
pub use content::{InlineIcon, caption, icon_points, node_icons};
#[cfg(test)]
pub use detail::PANE_PADDING;
pub use inline::InlineFrame;
#[cfg(test)]
pub use inline::{CONTENT_ID, FRAME_ID};
pub use status::announced_text;

pub use collection::ListOrder;
pub(crate) use collection::held;
use collection::{
    Built, ShownSection, built, first_row_height, geometry, layout_geometry, row_size, shown,
};
use content::{Cap, Drawer, badge_tone, holds_shrinkable, time_label_entity};
use detail::split_share;

/// The host's words for a filtered list that kept nothing.
const NO_MATCHES: &str = "No matches";
/// What an inert slot shows and a reader hears for it, followed by its
/// place in the list.
const ITEM_NOT_SHOWN: &str = "Item not shown";
/// Room left of an inert slot's text, where a row's icon starts.
const INERT_PADDING_X: f32 = 16.0;
/// The host of the markdown link that has keyboard focus, as the surface's
/// last frame found it (`now`) and the frame before (`before`). A change
/// draws the window once more, so its owner's footer follows.
#[derive(Debug, Default)]
pub struct LinkFocusState {
    pub now: Option<String>,
    before: Option<String>,
}

pub type LinkFocus = Rc<std::cell::RefCell<LinkFocusState>>;

/// The scroll of the detail a surface last drew with content (`handle`),
/// which its owner reads to scroll the detail while focus stays in the
/// field, and whether it overflowed when last laid out. A change of the
/// overflow draws the window again, so its owner's keys follow.
#[derive(Default)]
pub struct DetailScrollState {
    pub handle: Option<gpui::ScrollHandle>,
    /// The scrolling list of the detail's code, which scrolls itself while
    /// the pane around it does not overflow.
    pub code: Option<gpui::Entity<VirtualList>>,
    overflowed: bool,
}

impl DetailScrollState {
    /// Whether the detail has more to show than its pane: the pane
    /// overflows, or the code in it does. As of the last layout.
    pub fn overflows(&self) -> bool {
        self.overflowed
    }

    /// Scrolls the detail half a page, down for `down`: the pane when it
    /// overflows, else the code in it.
    pub fn scroll_half_page(&self, down: bool, cx: &mut App) {
        let sign = if down { 1.0 } else { -1.0 };
        if let Some(handle) = &self.handle
            && torchsnap_ui::layout::detail_pane::overflows(handle)
        {
            let step = torchsnap_ui::layout::detail_pane::half_page(handle);
            torchsnap_ui::layout::detail_pane::scroll_by(handle, sign * step);
        } else if let Some(code) = &self.code {
            let step = code.read(cx).metrics().viewport / 2.0;
            code.update(cx, |list, cx| list.scroll_by(sign * step, cx));
        }
    }
}

pub type DetailScroll = Rc<std::cell::RefCell<DetailScrollState>>;

/// What a row shows for an item whose gadget sent no usable title.
pub const UNTITLED: &str = "Untitled";
/// The width a view's list fills unless a split gives it a pane of its
/// own: the launcher card's, which a launcher test holds equal.
pub const LIST_WIDTH: f32 = 680.0;
/// Room left and right of a view's display nodes.
const DISPLAY_INSET_X: f32 = 16.0;

/// The parsed documents of a view's markdown nodes, by node path, as the
/// host parsed them.
pub type Documents = Arc<HashMap<String, Arc<torchsnap_markdown::Document>>>;

/// A picture of a view as the launcher decodes it: from the bytes of
/// `source`, fitted into a box of `box_px` device pixels as `fit` says.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ImageRequest {
    pub source: torchsnap_gadget_ui::model::ImageSource,
    pub box_px: (u32, u32),
    pub fit: torchsnap_ui::image::Fit,
}

/// A decoded picture, or the end of trying: the placeholder stays.
#[derive(Clone)]
pub enum ShownImage {
    Ready(Arc<gpui::RenderImage>),
    Failed,
}

/// A place of a view the selection can rest on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceStop {
    Inline,
    /// A place of the list by its index in the whole list the gadget has:
    /// a held item, an inert slot or a place the tree does not hold.
    Item(usize),
    /// The empty state, the gadget's or the host's "No matches".
    Empty,
}

type StopHandler = Rc<dyn Fn(SurfaceStop, &mut Window, &mut App)>;
type ImagesHandler = Rc<dyn Fn(Vec<ImageRequest>, &mut Window, &mut App)>;
type MeasureHandler = Rc<dyn Fn(SurfaceMeasure, &mut Window, &mut App)>;

/// A surface's layout as GPUI laid it out, in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurfaceMeasure {
    /// Where the list starts below the surface's top.
    pub list_top: f32,
    /// Where the inline frame starts and how tall it is, when it scrolls
    /// in the column the places count from; `None` where it stands above.
    pub inline: Option<(f32, f32)>,
    /// The whole surface, or with a split the column of the list's pane,
    /// from which `list_top` and `inline` count too.
    pub height: f32,
    /// How tall what stands above a split is; 0 without one.
    pub above: f32,
}

/// A gadget's view as an element.
#[derive(IntoElement)]
pub struct ViewSurface<I: Eq + Hash + Clone + 'static> {
    view: Arc<ValidView<I>>,
    filtered: Option<Arc<Filtered>>,
    selected: Option<SurfaceStop>,
    scroll: f32,
    window_height: f32,
    /// Where the list starts below the surface's top, as the last frame
    /// laid it out.
    list_top: f32,
    /// The list's own scroll and room, when it scrolls apart from the
    /// surface (in a split's pane); `None` scrolls it with the surface.
    list_viewport: Option<(f32, f32)>,
    /// Whether a place of the list the tree does not hold draws its
    /// stand-in; until then it keeps its room empty.
    stand_ins: bool,
    /// The list's width, which sets a grid's columns; `None` until the
    /// caller names it.
    list_width: Option<f32>,
    /// Where the surface leaves the scroll of the detail it draws, for the
    /// owner to scroll it from outside.
    detail_scroll: Option<DetailScroll>,
    /// Where the surface leaves the host of the focused link.
    link_focus: Option<LinkFocus>,
    /// What the nodes' state is keyed under; see [`ViewSurface::session`].
    state: SharedString,
    markdown: Documents,
    on_link: Option<content::LinkHandler>,
    /// Drawn over a split's list pane, such as its scrollbar.
    pane_overlay: Option<AnyElement>,
    images: Arc<HashMap<ImageRequest, ShownImage>>,
    on_images: Option<ImagesHandler>,
    on_measure: Option<MeasureHandler>,
    icons: HashMap<I, InlineIcon>,
    time_source: Arc<dyn TimeSource>,
    on_hover: Option<StopHandler>,
    on_click: Option<StopHandler>,
}

impl<I: Eq + Hash + Clone + 'static> ViewSurface<I> {
    /// `room` is the surface's visible height in points: the caller clips
    /// the surface to it, and the rows outside it and a page around it are
    /// not built.
    pub fn new(
        view: Arc<ValidView<I>>,
        icons: HashMap<I, InlineIcon>,
        time_source: Arc<dyn TimeSource>,
        window_height: f32,
    ) -> Self {
        Self {
            view,
            filtered: None,
            selected: None,
            scroll: 0.0,
            window_height,
            list_top: 0.0,
            list_viewport: None,
            stand_ins: false,
            list_width: None,
            detail_scroll: None,
            link_focus: None,
            state: SharedString::new_static("view"),
            markdown: Documents::default(),
            on_link: None,
            pane_overlay: None,
            images: Arc::default(),
            on_images: None,
            on_measure: None,
            icons,
            time_source,
            on_hover: None,
            on_click: None,
        }
    }

    /// What the host's matcher kept of the list for the query.
    #[must_use]
    pub fn filtered(mut self, filtered: Option<Arc<Filtered>>) -> Self {
        self.filtered = filtered;
        self
    }

    #[must_use]
    pub fn selected(mut self, stop: Option<SurfaceStop>) -> Self {
        self.selected = stop;
        self
    }

    /// How far the surface is scrolled, in points: the display nodes, the
    /// inline and the list scroll as one.
    #[must_use]
    pub fn scroll(mut self, scroll: f32) -> Self {
        self.scroll = scroll.max(0.0);
        self
    }

    /// Where the list starts below the surface's top, as `on_measure` last
    /// reported it; it decides which rows the room shows.
    #[must_use]
    pub fn list_top(mut self, list_top: f32) -> Self {
        self.list_top = list_top.max(0.0);
        self
    }

    /// The list's own scroll and visible height, for a list that scrolls
    /// apart from the surface.
    #[must_use]
    pub fn list_viewport(mut self, scroll: f32, window_height: f32) -> Self {
        self.list_viewport = Some((scroll.max(0.0), window_height));
        self
    }

    /// Has the surface leave the host of the markdown link that has focus
    /// in `link_focus`.
    #[must_use]
    pub fn link_focus(mut self, link_focus: LinkFocus) -> Self {
        self.link_focus = Some(link_focus);
        self
    }

    /// Has the surface leave the scroll of the detail it shows in
    /// `detail_scroll`, and `None` there while it shows none.
    #[must_use]
    pub fn detail_scroll(mut self, detail_scroll: DetailScroll) -> Self {
        self.detail_scroll = Some(detail_scroll);
        self
    }

    /// The list's width when it is not [`LIST_WIDTH`]; a grid fits its
    /// columns to it, and the caller's [`list_layout`] must take the same.
    /// With a split it is the width of the list's pane, the share of
    /// [`LIST_WIDTH`] the split gives the list, and the detail pane has the
    /// rest. Left out, a split's list has that share.
    #[must_use]
    pub fn list_width(mut self, width: f32) -> Self {
        self.list_width = Some(width);
        self
    }

    /// The list's width: the one named, or the card's.
    fn list_width_or_card(&self) -> f32 {
        self.list_width.unwrap_or(LIST_WIDTH)
    }

    /// Draw the stand-ins of the places the tree does not hold.
    #[must_use]
    pub fn stand_ins(mut self, shown: bool) -> Self {
        self.stand_ins = shown;
        self
    }

    /// The session the view belongs to. The state the surface keeps for
    /// its nodes, such as a scroll area's offset, is the session's own.
    #[must_use]
    pub fn session(mut self, id: u64) -> Self {
        self.state = SharedString::from(format!("session-{id}"));
        self
    }

    /// The pictures the launcher decoded for the view so far.
    #[must_use]
    pub fn images(mut self, shown: Arc<HashMap<ImageRequest, ShownImage>>) -> Self {
        self.images = shown;
        self
    }

    /// Runs after each frame with the pictures the frame drew, in tree
    /// order, so the launcher decodes what shows.
    #[must_use]
    pub fn on_images(
        mut self,
        handler: impl Fn(Vec<ImageRequest>, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_images = Some(Rc::new(handler));
        self
    }

    /// Drawn over the list's pane of a split, such as the list's
    /// scrollbar; a view without a split draws nothing of it.
    #[must_use]
    pub fn pane_overlay(mut self, overlay: impl IntoElement) -> Self {
        self.pane_overlay = Some(overlay.into_any_element());
        self
    }

    /// The parsed documents of the view's markdown nodes, by node path.
    #[must_use]
    pub fn markdown(mut self, documents: Documents) -> Self {
        self.markdown = documents;
        self
    }

    /// Runs for a click or a key press on a markdown link with the link's
    /// address in the tree, `<node path>#link<n>`.
    #[must_use]
    pub fn on_link(mut self, handler: impl Fn(String, &mut Window, &mut App) + 'static) -> Self {
        self.on_link = Some(Rc::new(handler));
        self
    }

    /// Runs with the surface's layout each time it is laid out: where the
    /// list starts and the whole height. Texts wrap, so only the layout
    /// knows these.
    #[must_use]
    pub fn on_measure(
        mut self,
        handler: impl Fn(SurfaceMeasure, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_measure = Some(Rc::new(handler));
        self
    }

    /// Runs for every mouse move over a stop.
    #[must_use]
    pub fn on_hover(
        mut self,
        handler: impl Fn(SurfaceStop, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_hover = Some(Rc::new(handler));
        self
    }

    #[must_use]
    pub fn on_click(
        mut self,
        handler: impl Fn(SurfaceStop, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

/// Every icon a view draws with the box it is drawn at, in points: the
/// display nodes' and the inline's at their size, the rows' at a list
/// icon's, the accessories' small.
pub fn view_icons<I>(view: &ValidView<I>) -> Vec<(&I, f32)> {
    let display = view
        .header()
        .iter()
        .chain(view.inline().map(|inline| inline.content()))
        .chain(view.between())
        .chain(view.footer())
        .flat_map(node_icons)
        .map(|(icon, size)| (icon, icon_points(size)));
    let rows = view.collection().into_iter().flat_map(|collection| {
        let items = collection.items().iter().filter_map(|slot| slot.item());
        let empty = collection.empty().and_then(|empty| empty.icon());
        items
            .flat_map(|item| {
                let accessories =
                    item.accessories()
                        .iter()
                        .filter_map(|accessory| match accessory {
                            ValidAccessory::Icon {
                                icon: Some(icon), ..
                            } => Some((icon, icon_points(IconSize::Small))),
                            _ => None,
                        });
                item.icon()
                    .map(|icon| (icon, ListIcon::SIZE))
                    .into_iter()
                    .chain(accessories)
            })
            .chain(empty.map(|icon| (icon, ListIcon::SIZE)))
    });
    display.chain(rows).collect()
}

/// How many columns a list of `collection` has when it is `width` points
/// wide: a grid's, 1 for rows. The one place that says how the list's width
/// makes its columns.
pub fn columns_of<I>(collection: &ValidCollection<I>, width: f32) -> u32 {
    match layout_geometry(collection, width) {
        LayoutGeometry::Grid(grid) => grid.columns,
        LayoutGeometry::Rows(_) => 1,
    }
}

/// The places of the view's list it shows, in order, with where each
/// one's row starts below the list's top and the rows' height: the stops
/// of the list and the arithmetic the caller pages with.
pub struct ListLayout {
    pub order: ListOrder,
    pub geometry: torchsnap_gadget_ui::ui::geometry::CollectionGeometry,
}

impl ListLayout {
    /// How many items stand side by side: a grid's columns, 1 for rows.
    pub fn columns(&self) -> u32 {
        match self.geometry.layout() {
            LayoutGeometry::Rows(_) => 1,
            LayoutGeometry::Grid(grid) => grid.columns,
        }
    }
}

/// The line that names `selected` when the view's list is a grid and the
/// selection is a held item. The caller draws it under the view's room, so
/// it stays in sight however far the grid scrolls.
pub fn grid_caption<I>(view: &ValidView<I>, selected: Option<SurfaceStop>) -> Option<GridCaption> {
    let collection = view.collection()?;
    if !matches!(
        collection.layout(),
        torchsnap_gadget_ui::ui::CollectionLayout::Grid(..)
    ) {
        return None;
    }
    let Some(SurfaceStop::Item(index)) = selected else {
        return None;
    };
    let item = held(collection, index)?.item()?;
    let title = match item.title() {
        "" => UNTITLED,
        title => title,
    };
    let caption =
        GridCaption::new(title.to_owned()).title_matches(positions(item.title_highlights()));
    Some(match item.subtitle() {
        Some(subtitle) => caption
            .subtitle(subtitle.to_owned())
            .subtitle_matches(positions(item.subtitle_highlights())),
        None => caption,
    })
}

/// The layout of `collection` as the surface draws it for `filtered` in a
/// list `width` points wide.
pub fn list_layout<I>(
    collection: &ValidCollection<I>,
    filtered: Option<&Filtered>,
    width: f32,
) -> ListLayout {
    let sections = shown(collection, filtered);
    let geometry = geometry(&sections, layout_geometry(collection, width));
    ListLayout {
        order: collection::shown_order(collection, filtered),
        geometry,
    }
}

/// A row's icon as the list draws it: the cache's picture, a box that
/// waits while the cache has none yet, and the list's fallback for an item
/// without an icon.
fn list_icon(icon: Option<Option<&InlineIcon>>) -> ListIcon {
    match icon {
        None => ListIcon::fallback(),
        Some(Some(InlineIcon::Hero(path))) => ListIcon::hero(path.clone()),
        Some(Some(InlineIcon::Emoji(emoji))) => ListIcon::emoji(emoji.clone()),
        Some(Some(InlineIcon::Image(image))) => ListIcon::image(image.clone()),
        Some(Some(InlineIcon::Empty) | None) => ListIcon::pending(),
    }
}

/// What a reader hears for an accessory icon: its label, or nothing for a
/// decorative one.
fn accessory_icon_words(label: Option<&String>) -> Option<String> {
    label.cloned()
}

/// The ui crate's height class for the model's.
fn row_height(size: torchsnap_gadget_ui::ui::RowSize) -> RowHeight {
    match size {
        torchsnap_gadget_ui::ui::RowSize::Single => RowHeight::Single,
        torchsnap_gadget_ui::ui::RowSize::Double => RowHeight::Double,
        torchsnap_gadget_ui::ui::RowSize::Triple => RowHeight::Triple,
        // A height the host does not know yet reads as a single row.
        _ => RowHeight::Single,
    }
}

/// An inert slot is an option of the list a reader hears as "Item not
/// shown, 3 of 40": `index` is its place from 0, `total` the list's length.
fn inert_accessible(selected: bool, index: usize, total: usize) -> Accessible {
    Accessible::labelled(Role::ListBoxOption, ITEM_NOT_SHOWN)
        .in_set(index + 1, total)
        .selected(selected)
}

/// The inline's name for assistive technology: its title and caption.
pub fn inline_label<I>(title: &str, content: &ValidNode<I>) -> String {
    match caption(content) {
        Some(caption) => format!("{title}, {caption}"),
        None => title.to_owned(),
    }
}

/// How much of a view stands above its list at full width.
struct AboveList {
    header: usize,
    inline: bool,
    between: usize,
}

/// The parts of a frame the two shapes of a view share.
struct Assembly {
    /// The inline's frame with the marker that reports where it stands.
    inline: Option<gpui::Div>,
    status: Option<AnyElement>,
    /// Drawn over the pane the list scrolls in, such as its scrollbar.
    overlay: Option<AnyElement>,
    /// Reports the layout after it is made; last, so the parts' markers
    /// have reported by the time it runs, as GPUI prepaints children in
    /// order.
    report: AnyElement,
    measured: Rc<std::cell::RefCell<SurfaceParts>>,
}

/// A canvas over its parent that gives the bounds of the parent to `part`
/// once the layout is made.
fn marker(
    measured: &Rc<std::cell::RefCell<SurfaceParts>>,
    part: fn(&mut SurfaceParts, gpui::Bounds<gpui::Pixels>),
) -> impl IntoElement {
    let measured = Rc::clone(measured);
    canvas(
        move |bounds, _, _| part(&mut measured.borrow_mut(), bounds),
        |_, (), _, _| {},
    )
    .absolute()
    .top(px(0.))
    .left(px(0.))
    .size_full()
}

impl<I: Eq + Hash + Clone + 'static> RenderOnce for ViewSurface<I> {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = Theme::of(cx);
        // A detail drawn below puts its scroll back.
        if let Some(detail_scroll) = &self.detail_scroll {
            let mut state = detail_scroll.borrow_mut();
            state.handle.take();
            state.code.take();
        }
        // A focused link drawn below names its host again.
        if let Some(link_focus) = &self.link_focus {
            let mut link_focus = link_focus.borrow_mut();
            link_focus.before = link_focus.now.take();
        }
        // The pictures this frame draws, collected while the nodes are
        // built and handed on once the frame is laid out.
        let requests: Rc<std::cell::RefCell<Vec<ImageRequest>>> = Rc::default();
        let drawer = Drawer {
            palette: theme.colors,
            metrics: theme.metrics,
            mono: theme.fonts.mono,
            icons: &self.icons,
            time_source: &self.time_source,
            spoken: true,
            stops: true,
            state: self.state.clone(),
            cap: Cap::Parent,
            in_detail_column: false,
            fits_parent: true,
            markdown: &self.markdown,
            on_link: self.on_link.clone(),
            link_focus: self.link_focus.clone(),
            images: &self.images,
            requests: &requests,
            code_lists: None,
            fact_cells: false,
        };
        // Where the list and the inline stand comes back from the layout:
        // a canvas at the list's top, one around the inline where it scrolls
        // with the list, one around the scrolling column and one over the
        // whole surface report their bounds after the layout.
        let measured: Rc<std::cell::RefCell<SurfaceParts>> = Rc::default();
        let inline = self
            .inline_frame(&requests)
            .map(|frame| div().relative().w_full().child(frame));
        let assembly = Assembly {
            inline,
            status: self.view.status().map(status::line),
            overlay: self.pane_overlay.take(),
            report: self.report(&requests, &measured).into_any_element(),
            measured,
        };
        match self.view.split() {
            Some(split) => self.split_view(split, &drawer, assembly, window, cx),
            None => self.plain_view(&drawer, assembly, window, cx),
        }
    }
}

impl<I: Eq + Hash + Clone + 'static> ViewSurface<I> {
    /// The inline's frame, with what hovers and clicks on it.
    fn inline_frame(
        &self,
        requests: &Rc<std::cell::RefCell<Vec<ImageRequest>>>,
    ) -> Option<InlineFrame<I>> {
        self.view.inline().map(|inline| {
            let selected = self.selected == Some(SurfaceStop::Inline);
            let accessible = Accessible::labelled(
                Role::ListBoxOption,
                inline_label(inline.title(), inline.content()),
            )
            .selected(selected);
            let frame = InlineFrame::new(
                accessible,
                Arc::new(inline.content().clone()),
                self.icons.clone(),
                self.time_source.clone(),
            )
            .markdown(Arc::clone(&self.markdown))
            .images(Arc::clone(&self.images))
            .requests_into(Rc::clone(requests))
            .on_link(self.on_link.clone())
            .selected(selected);
            let frame = match &self.link_focus {
                Some(link_focus) => frame.link_focus(Rc::clone(link_focus)),
                None => frame,
            };
            let frame = match &self.on_hover {
                Some(hover) => {
                    let hover = Rc::clone(hover);
                    frame.on_mouse_move(move |_, window, cx| hover(SurfaceStop::Inline, window, cx))
                }
                None => frame,
            };
            match &self.on_click {
                Some(click) => {
                    let click = Rc::clone(click);
                    frame.on_click(move |_, window, cx| click(SurfaceStop::Inline, window, cx))
                }
                None => frame,
            }
        })
    }

    /// The canvas that runs once the frame is laid out: it hands the
    /// pictures the frame drew on, tells the owner whether the detail
    /// overflows or a link's host changed, and reports the layout.
    fn report(
        &self,
        requests: &Rc<std::cell::RefCell<Vec<ImageRequest>>>,
        measured: &Rc<std::cell::RefCell<SurfaceParts>>,
    ) -> impl IntoElement {
        let on_measure = self.on_measure.clone();
        let on_images = self.on_images.clone();
        let link_focus = self.link_focus.clone();
        let detail_scroll = self.detail_scroll.clone();
        let (asked, parts) = (Rc::clone(requests), Rc::clone(measured));
        canvas(
            move |bounds, window, cx| {
                // The detail now overflows or no longer does: the owner's
                // keys for it change with the next frame.
                if let Some(detail_scroll) = &detail_scroll {
                    let mut state = detail_scroll.borrow_mut();
                    let overflows = state
                        .handle
                        .as_ref()
                        .is_some_and(torchsnap_ui::layout::detail_pane::overflows)
                        || state
                            .code
                            .as_ref()
                            .is_some_and(|code| code.read(cx).metrics().is_scrollable());
                    if overflows != state.overflowed {
                        state.overflowed = overflows;
                        window.refresh();
                    }
                }
                // Focus moved to another link's host or off the links: the
                // owner, drawn before this frame's links, draws again.
                if let Some(link_focus) = &link_focus {
                    let link_focus = link_focus.borrow();
                    if link_focus.now != link_focus.before {
                        window.refresh();
                    }
                }
                if let Some(on_images) = &on_images {
                    let asked = std::mem::take(&mut *asked.borrow_mut());
                    on_images(asked, window, cx);
                }
                let parts = parts.borrow();
                // A split's list scrolls in its pane, so its places count
                // from the top of the pane's column.
                let column = parts.column.unwrap_or(bounds);
                let top = f32::from(column.origin.y);
                let measure = SurfaceMeasure {
                    list_top: parts
                        .list
                        .map_or(0.0, |list| f32::from(list.origin.y) - top),
                    inline: parts.inline.map(|inline| {
                        (
                            f32::from(inline.origin.y) - top,
                            f32::from(inline.size.height),
                        )
                    }),
                    height: f32::from(column.size.height),
                    // What stands above a split; without one, all that
                    // is not the list's pane.
                    above: parts.above.map_or_else(
                        || {
                            parts.pane.map_or(0.0, |pane| {
                                f32::from(bounds.size.height - pane.size.height)
                            })
                        },
                        |above| f32::from(above.size.height),
                    ),
                };
                if let Some(on_measure) = &on_measure {
                    on_measure(measure, window, cx);
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .top(px(0.))
        .left(px(0.))
        .size_full()
    }

    /// A view with a split: what stands above it at full width, then the
    /// list's pane beside the detail pane.
    fn split_view(
        &self,
        split: &torchsnap_gadget_ui::model::ValidSplit<I>,
        drawer: &Drawer<'_, I>,
        assembly: Assembly,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let Assembly {
            inline,
            status,
            overlay,
            report,
            measured,
        } = assembly;
        let marker = |part| marker(&measured, part);
        // The display nodes stand inset from the window's edge, where the
        // inline frame's content and the status line start; the rows and
        // the inline frame reach the edge themselves, since they draw
        // their selection across the whole width.
        let block = |nodes: &[ValidNode<I>], window: &mut Window, cx: &mut App| {
            (!nodes.is_empty()).then(|| {
                div()
                    .w_full()
                    .max_h_full()
                    .px(px(DISPLAY_INSET_X))
                    .flex()
                    .flex_col()
                    .gap(px(HOST.frame_padding_y))
                    .children(
                        nodes
                            .iter()
                            .map(|node| drawer.node(node, Axis::Vertical, window, cx)),
                    )
            })
        };
        // What stands above the split at full width is cut from the
        // header, the inline and the nodes between; the rest stand in the
        // list's pane, which scrolls on its own.
        let above = split.above();
        let above = AboveList {
            header: above.header,
            inline: above.inline,
            between: above.between,
        };
        let header_nodes = self.view.header();
        let between_nodes = self.view.between();
        let (header_above, header_rest) =
            header_nodes.split_at(above.header.min(header_nodes.len()));
        let (between_above, between_rest) =
            between_nodes.split_at(above.between.min(between_nodes.len()));
        // What stands first keeps the room an inline's content keeps from
        // the query field.
        let header_above =
            block(header_above, window, cx).map(|header| header.pt(px(HOST.frame_padding_y)));
        let header =
            block(header_rest, window, cx).map(|header| header.pt(px(HOST.frame_padding_y)));
        let between_above = block(between_above, window, cx);
        let between = block(between_rest, window, cx);
        let footer = block(self.view.footer(), window, cx);
        // In a split an empty list stands as its empty state in the detail
        // pane, and the list's pane holds nothing of it.
        let list = self
            .view
            .collection()
            .filter(|collection| !self.shows_nothing(collection))
            .map(|collection| self.list(collection, drawer, window, cx));
        // An inline that stands above the split does not scroll; one in
        // the list's pane scrolls with the list, so its place is measured.
        let (inline_above, inline) = if above.inline {
            (inline, None)
        } else {
            (
                None,
                inline.map(|inline| {
                    inline.child(marker(|parts, bounds| parts.inline = Some(bounds)))
                }),
            )
        };
        let list = list.map(|list| {
            div()
                .relative()
                .w_full()
                .child(list)
                .child(marker(|parts, bounds| parts.list = Some(bounds)))
        });
        let column = div()
            .relative()
            .w_full()
            .mt(px(-self.scroll))
            .flex()
            .flex_col()
            .gap(px(HOST.frame_padding_y))
            .children(header)
            .children(inline)
            .children(between)
            .children(list)
            .children(footer)
            .children(status);

        let column = column
            .id("gadget-view-column")
            .child(marker(|parts, bounds| parts.column = Some(bounds)));
        let above_part = (header_above.is_some()
            || inline_above.is_some()
            || between_above.is_some())
        .then(|| {
            // What stands above gives way to the list's pane, which keeps
            // at least one of its rows. The pictures, code and scroll
            // areas in it take a percentage of the height it has left.
            div()
                .debug_selector(|| "view-split-above".into())
                .relative()
                .w_full()
                .max_h_full()
                .flex_shrink(1.0)
                .min_h_0()
                .overflow_hidden()
                .flex()
                .flex_col()
                .gap(px(HOST.frame_padding_y))
                .pb(px(HOST.frame_padding_y))
                .children(header_above)
                .children(inline_above)
                .children(between_above)
                .child(marker(|parts, bounds| parts.above = Some(bounds)))
        });
        let pane_floor = self.view.collection().map_or(HOST.text_body, |collection| {
            first_row_height(layout_geometry(collection, self.list_width_or_card()))
        });
        let second = self.second_pane(split, drawer, window, cx);
        // The list's pane: the column scrolls inside it, the pane's
        // overlay (the scrollbar) lies over it.
        let body = SplitPane::new(
            SharedString::from(format!("view-split:{}", split.path())),
            split_share(split.share()),
            div()
                .debug_selector(|| "view-split-first".into())
                .relative()
                .size_full()
                .overflow_hidden()
                .child(column)
                .children(overlay),
            div()
                .debug_selector(|| "view-split-second".into())
                .size_full()
                // The pane scrolls itself; the wheel that scrolled it does
                // not move the list beside it.
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .child(second),
        );
        div()
            .id("gadget-view")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .children(above_part)
            .child(div().flex_1().min_h(px(pane_floor)).w_full().child(body))
            .child(report)
            .into_any_element()
    }

    /// A view without a split: a column of the display nodes, the inline
    /// and the list, which has the view's height. The nodes keep their
    /// height and what does not fit is clipped; a picture, a code block or
    /// a scroll area gives way to the height the list needs, which keeps
    /// at least one row. Only the list and the scroll nodes scroll.
    fn plain_view(
        &self,
        drawer: &Drawer<'_, I>,
        assembly: Assembly,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let Assembly {
            inline,
            status,
            overlay,
            report,
            measured,
        } = assembly;
        let list = self
            .view
            .collection()
            .map(|collection| self.list(collection, drawer, window, cx));
        // The display nodes stand inset from the window's edge, where the
        // inline frame's content and the status line start; the rows and
        // the inline frame reach the edge themselves, since they draw
        // their selection across the whole width. Each node stands in the
        // column itself, so what it takes a percentage of is the view's
        // height.
        let display = |nodes: &[ValidNode<I>], first: bool, window: &mut Window, cx: &mut App| {
            nodes
                .iter()
                .enumerate()
                .map(|(index, node)| {
                    let gives_way = holds_shrinkable(node);
                    div()
                        .debug_selector(move || format!("view-display-{index}"))
                        .w_full()
                        .px(px(DISPLAY_INSET_X))
                        // What stands first keeps the room an inline's
                        // content keeps from the query field.
                        .when(first && index == 0, |node| {
                            node.pt(px(HOST.frame_padding_y))
                        })
                        .flex()
                        .flex_col()
                        .when(gives_way, |node| {
                            node.flex_shrink(1.0).min_h_0().overflow_hidden()
                        })
                        .when(!gives_way, |node| node.flex_none())
                        .child(drawer.node(node, Axis::Vertical, window, cx))
                        .into_any_element()
                })
                .collect::<Vec<_>>()
        };
        let header = display(self.view.header(), true, window, cx);
        let between = display(self.view.between(), false, window, cx);
        let footer = display(self.view.footer(), false, window, cx);
        // The list scrolls in a pane of its own that takes the height the
        // rest leaves, and at least one row.
        let pane = list.map(|list| {
            let pane_floor = self.view.collection().map_or(HOST.text_body, |collection| {
                first_row_height(layout_geometry(collection, self.list_width_or_card()))
            });
            let column = div()
                .id("gadget-view-column")
                .relative()
                .w_full()
                .mt(px(-self.scroll))
                .child(
                    div()
                        .relative()
                        .w_full()
                        .child(list)
                        .child(marker(&measured, |parts, bounds| parts.list = Some(bounds))),
                )
                .child(marker(&measured, |parts, bounds| {
                    parts.column = Some(bounds)
                }));
            div()
                .debug_selector(|| "view-list-pane".into())
                .relative()
                .flex_1()
                .min_h(px(pane_floor))
                .w_full()
                .overflow_hidden()
                .child(column)
                .children(overlay)
                .child(marker(&measured, |parts, bounds| parts.pane = Some(bounds)))
                .into_any_element()
        });
        div()
            .id("gadget-view")
            .debug_selector(|| "view-column".into())
            .relative()
            .size_full()
            .overflow_hidden()
            .flex()
            .flex_col()
            .gap(px(HOST.frame_padding_y))
            .children(header)
            .children(inline.map(|inline| inline.flex_none()))
            .children(between)
            .children(pane)
            .children(footer)
            .children(status.map(|status| div().flex_none().child(status)))
            .child(report)
            .into_any_element()
    }
}

/// What a grid's cells are drawn from: the list, its shown sections,
/// their geometry and the grid's columns and cell box.
struct GridFrame<'a, I> {
    collection: &'a ValidCollection<I>,
    sections: &'a [ShownSection],
    geometry: &'a torchsnap_gadget_ui::ui::geometry::CollectionGeometry,
    grid: GridGeometry,
}

impl<I> Clone for GridFrame<'_, I> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<I> Copy for GridFrame<'_, I> {}

impl<I: Eq + Hash + Clone + 'static> ViewSurface<I> {
    /// The list: its built rows between two spacers that keep its whole
    /// height, or its empty state.
    fn list(
        &self,
        collection: &ValidCollection<I>,
        drawer: &Drawer<'_, I>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let sections = shown(collection, self.filtered.as_deref());
        if sections.iter().all(|section| section.rows.is_empty()) {
            return self.empty(collection);
        }
        let layout = layout_geometry(collection, self.list_width_or_card());
        let size = row_size(layout);
        let geometry = geometry(&sections, layout);
        // The list scrolls with the surface, unless it has a viewport of
        // its own: the room shows it from the surface's scroll less the
        // list's own top.
        let (scroll, window_height) = self
            .list_viewport
            .unwrap_or((self.scroll - self.list_top, self.window_height));
        let Built { rows, above, below } = built(&geometry, scroll, window_height);
        if let LayoutGeometry::Grid(grid) = layout {
            let frame = GridFrame {
                collection,
                sections: &sections,
                geometry: &geometry,
                grid,
            };
            let cells = self.grid(&frame, rows, drawer, window, cx);
            return div()
                .id(SharedString::from(format!(
                    "view-list:{}",
                    collection.path()
                )))
                .w_full()
                .flex()
                .flex_col()
                .child(div().h(px(above)).flex_none())
                .child(div().px(px(GRID_INSET)).child(cells))
                .child(div().h(px(below)).flex_none())
                .into_any_element();
        }
        let mut children: Vec<AnyElement> = vec![div().h(px(above)).flex_none().into_any_element()];
        let mut first = 0u32;
        for (position, section) in sections.iter().enumerate() {
            let count = u32::try_from(section.rows.len()).unwrap_or(u32::MAX);
            let range = first..first + count;
            first += count;
            let start = rows.start.max(range.start);
            let end = rows.end.min(range.end);
            if start >= end {
                continue;
            }
            let part = SectionPart {
                collection,
                position,
                section,
                rows: (start - range.start) as usize..(end - range.start) as usize,
                with_header: start == range.start,
                size,
            };
            children.push(self.section(&part, drawer, window, cx));
        }
        children.push(div().h(px(below)).flex_none().into_any_element());

        div()
            .id(SharedString::from(format!(
                "view-list:{}",
                collection.path()
            )))
            .w_full()
            .flex()
            .flex_col()
            .children(children)
            .into_any_element()
    }

    /// The built cells of a grid, in rows of its columns; every section
    /// starts a new row under its header. `built` are the cells' positions
    /// in the shown order.
    fn grid(
        &self,
        frame: &GridFrame<'_, I>,
        built: std::ops::Range<u32>,
        drawer: &Drawer<'_, I>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let GridFrame {
            collection,
            sections,
            geometry,
            grid,
        } = *frame;
        let mut rows: Vec<GridRow> = Vec::new();
        let mut first = 0u32;
        for (position, section) in sections.iter().enumerate() {
            let count = u32::try_from(section.rows.len()).unwrap_or(u32::MAX);
            let range = first..first + count;
            first += count;
            let start = built.start.max(range.start);
            let end = built.end.min(range.end);
            if start >= end {
                continue;
            }
            if let Some(title) = section.title.as_ref().filter(|_| start == range.start) {
                let id = format!("view-section:{}:{position}:header", collection.path());
                rows.push(GridRow::Header(
                    SectionHeader::new(SharedString::from(id), title.clone()).into_any_element(),
                ));
            }
            let mut row: Vec<GridCell> = Vec::new();
            let mut row_number = None;
            for shown_position in start..end {
                let (cell_row, column) = geometry.row_of(shown_position);
                if row_number.is_some_and(|number| number != cell_row) {
                    rows.push(GridRow::Cells(std::mem::take(&mut row)));
                }
                row_number = Some(cell_row);
                let shown = section
                    .rows
                    .row((shown_position - range.start) as usize, collection);
                let place = (cell_row as usize + 1, column as usize + 1);
                row.push(self.cell(frame, shown.index, place, drawer, window, cx));
            }
            if !row.is_empty() {
                rows.push(GridRow::Cells(row));
            }
        }
        let mut item_grid = ItemGrid::new(
            SharedString::from(format!("view-grid:{}", collection.path())),
            collection.label().to_owned(),
            collection.total() as usize,
            (grid.cell_width, grid.cell_height),
        )
        .rows(rows);
        if let Some(hover) = &self.on_hover {
            let hover = Rc::clone(hover);
            item_grid = item_grid
                .on_hover(move |index, window, cx| hover(SurfaceStop::Item(index), window, cx));
        }
        if let Some(click) = &self.on_click {
            let click = Rc::clone(click);
            item_grid = item_grid
                .on_click(move |index, window, cx| click(SurfaceStop::Item(index), window, cx));
        }
        item_grid.into_any_element()
    }

    /// The cell of place `index` at its (row, column) from 1: the item's
    /// cell content, its icon when it has none, an empty cell for an inert
    /// slot, and a stand-in for a place the tree does not hold.
    fn cell(
        &self,
        frame: &GridFrame<'_, I>,
        index: usize,
        place: (usize, usize),
        drawer: &Drawer<'_, I>,
        window: &mut Window,
        cx: &mut App,
    ) -> GridCell {
        let GridFrame {
            collection, grid, ..
        } = *frame;
        let selected = self.selected == Some(SurfaceStop::Item(index));
        let Some(slot) = held(collection, index) else {
            let content = if self.stand_ins {
                torchsnap_ui::layout::selectable(
                    format!("view-stand-in-{index}"),
                    PlaceholderCell::new(
                        ElementId::named_usize("view-stand-in-cell", index),
                        (grid.cell_width, grid.cell_height),
                    ),
                )
                .into_any_element()
            } else {
                div().into_any_element()
            };
            return GridCell::new(index, place, "Loading", content).selected(selected);
        };
        let Some(item) = slot.item() else {
            return GridCell::new(index, place, ITEM_NOT_SHOWN, div()).selected(selected);
        };
        let title = match item.title() {
            "" => UNTITLED,
            title => title,
        };
        let content = match item.cell() {
            Some(cell) => drawer.node(cell, Axis::Vertical, window, cx),
            None => list_icon(item.icon().map(|icon| self.icons.get(icon))).into_any_element(),
        };
        GridCell::new(index, place, title.to_owned(), content).selected(selected)
    }

    /// The built rows of one section, with its header when its first row
    /// is built, inside the group its title names.
    fn section(
        &self,
        part: &SectionPart<'_, I>,
        drawer: &Drawer<'_, I>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let SectionPart {
            collection,
            position,
            section,
            rows,
            with_header,
            size,
        } = part;
        let (collection, position, with_header, size) =
            (*collection, *position, *with_header, *size);
        let id = SharedString::from(format!("view-section:{}:{position}", collection.path()));
        let header = section.title.as_ref().filter(|_| with_header).map(|title| {
            SectionHeader::new(SharedString::from(format!("{id}:header")), title.clone())
        });
        let built: Vec<AnyElement> = rows
            .clone()
            .map(|n| {
                let row = section.rows.row(n, collection);
                self.row(collection, &row, size, drawer, window, cx)
            })
            .collect();
        let group = match &section.title {
            Some(title) => SectionHeader::group(title.clone()),
            None => Accessible::new(Role::Group),
        };
        group
            .apply(div().id(id))
            .w_full()
            .flex()
            .flex_col()
            .children(header)
            .children(built)
            .into_any_element()
    }

    fn row(
        &self,
        collection: &ValidCollection<I>,
        shown: &collection::ShownRow,
        size: torchsnap_gadget_ui::ui::RowSize,
        drawer: &Drawer<'_, I>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let stop = SurfaceStop::Item(shown.index);
        let selected = self.selected == Some(stop);
        let id = SharedString::from(format!("view-row:{}:{}", collection.path(), shown.index));
        let Some(slot) = held(collection, shown.index) else {
            return self.stand_in(collection, shown.index, size);
        };
        let Some(item) = slot.item() else {
            let place = (shown.index, collection.total() as usize);
            return self.inert(id, stop, place, selected, size, cx);
        };
        let (title, untitled) = match item.title() {
            "" => (UNTITLED, true),
            title => (title, false),
        };
        let mut row = ListRow::new(id, title.to_owned())
            .muted_title(untitled)
            .title_matches(positions(&shown.title_highlights))
            .icon(list_icon(item.icon().map(|icon| self.icons.get(icon))))
            .height(row_height(size))
            .selected(selected);
        if let Some(subtitle) = item.subtitle() {
            row = row
                .subtitle(subtitle.to_owned())
                .subtitle_matches(positions(&shown.subtitle_highlights));
        }
        row = self.accessories(row, item, drawer, window, cx);
        if let Some(hover) = &self.on_hover {
            let hover = Rc::clone(hover);
            row = row.on_mouse_move(move |_, window, cx| hover(stop, window, cx));
        }
        if let Some(click) = &self.on_click {
            let click = Rc::clone(click);
            row = row.on_click(move |_, window, cx| click(stop, window, cx));
        }
        row.into_any_element()
    }

    fn accessories(
        &self,
        mut row: ListRow,
        item: &ValidItem<I>,
        drawer: &Drawer<'_, I>,
        window: &mut Window,
        cx: &mut App,
    ) -> ListRow {
        let theme = Theme::of(cx);
        let caption =
            content::text_size(torchsnap_gadget_ui::ui::TextStyle::Caption, &theme.metrics);
        for (index, accessory) in item.accessories().iter().enumerate() {
            row = match accessory {
                ValidAccessory::Text(text) => row.spoken_accessory(
                    text.clone(),
                    div()
                        .text_size(caption.size)
                        .line_height(caption.line_height)
                        .text_color(theme.colors.text_secondary)
                        .child(SharedString::from(text.clone())),
                ),
                ValidAccessory::Time { unix_seconds } => {
                    let spoken = time_label::format_time(
                        time_label::TimeStyle::Relative,
                        *unix_seconds,
                        self.time_source.now(),
                    );
                    let id: ElementId = SharedString::from(format!(
                        "view-accessory-time:{}:{index}:{unix_seconds}",
                        item.path()
                    ))
                    .into();
                    let label = time_label_entity(
                        id,
                        *unix_seconds,
                        torchsnap_gadget_ui::ui::TimeStyle::Relative,
                        &self.time_source,
                        window,
                        cx,
                    );
                    row.spoken_accessory(
                        spoken,
                        div()
                            .text_size(caption.size)
                            .line_height(caption.line_height)
                            .text_color(theme.colors.text_secondary)
                            .child(label),
                    )
                }
                ValidAccessory::Badge { label, tone } => row.spoken_accessory(
                    label.clone(),
                    Badge::new(
                        SharedString::from(format!("view-accessory-badge:{}:{index}", item.path())),
                        label.clone(),
                    )
                    .tone(badge_tone(*tone)),
                ),
                ValidAccessory::Icon { icon, label, .. } => {
                    let drawn = drawer.icon(
                        icon.as_ref(),
                        IconSize::Small,
                        torchsnap_gadget_ui::ui::Tone::Muted,
                    );
                    match accessory_icon_words(label.as_ref()) {
                        Some(words) => row.spoken_accessory(words, drawn),
                        None => row.accessory(drawn),
                    }
                }
                // A kind of a later vocabulary level takes no room.
                _ => row,
            };
        }
        row
    }

    /// A place of the list the tree does not hold: its row's room, empty
    /// while the window may arrive within a frame or two, then a stand-in.
    fn stand_in(
        &self,
        collection: &ValidCollection<I>,
        index: usize,
        size: torchsnap_gadget_ui::ui::RowSize,
    ) -> AnyElement {
        let id = SharedString::from(format!("view-stand-in:{}:{index}", collection.path()));
        let selected = self.selected == Some(SurfaceStop::Item(index));
        let row = PlaceholderRow::new(ElementId::from(id), size.points())
            .blank(!self.stand_ins)
            .selected(selected)
            .into_any_element();
        let row = if self.stand_ins {
            torchsnap_ui::layout::selectable(format!("view-stand-in-{index}"), row)
                .into_any_element()
        } else {
            row
        };
        if selected {
            torchsnap_ui::layout::selectable("view-selected-place", row).into_any_element()
        } else {
            row
        }
    }

    /// An inert slot: the row's room with a muted "Item not shown", and
    /// the selection like a row's. `place` is its index and the list's
    /// length.
    fn inert(
        &self,
        id: SharedString,
        stop: SurfaceStop,
        place: (usize, usize),
        selected: bool,
        size: torchsnap_gadget_ui::ui::RowSize,
        cx: &mut App,
    ) -> AnyElement {
        let theme = Theme::of(cx);
        let body = content::text_size(torchsnap_gadget_ui::ui::TextStyle::Body, &theme.metrics);
        let slot = inert_accessible(selected, place.0, place.1)
            .apply(div().id(ElementId::from(id)))
            .w_full()
            .h(px(size.points()))
            .flex()
            .items_center()
            .px(px(INERT_PADDING_X))
            .text_size(body.size)
            .line_height(body.line_height)
            .text_color(theme.colors.text_secondary)
            .when(selected, |slot| slot.bg(theme.colors.selection))
            .child(ITEM_NOT_SHOWN);
        let slot = match &self.on_hover {
            Some(hover) => {
                let hover = Rc::clone(hover);
                slot.on_mouse_move(move |_, window, cx| hover(stop, window, cx))
            }
            None => slot,
        };
        slot.into_any_element()
    }

    /// The empty state: the host's "No matches" when the query left
    /// nothing, else the gadget's, else nothing.
    fn empty(&self, collection: &ValidCollection<I>) -> AnyElement {
        let no_matches =
            collection.no_matches() || self.filtered.as_deref().is_some_and(Filtered::no_matches);
        let id = SharedString::from(format!("view-empty:{}", collection.path()));
        let selected = self.selected == Some(SurfaceStop::Empty);
        let state = if no_matches {
            EmptyState::new(id, NO_MATCHES)
        } else {
            let Some(empty) = collection.empty() else {
                return div().into_any_element();
            };
            let state = EmptyState::new(id, empty.title().to_owned());
            let state = match empty.description() {
                Some(description) => state.description(description.to_owned()),
                None => state,
            };
            match empty.icon() {
                Some(icon) => state.icon(list_icon(Some(self.icons.get(icon)))),
                None => state,
            }
        };
        let state = state.selected(selected);
        let state = match &self.on_click {
            Some(click) => {
                let click = Rc::clone(click);
                state.on_click(move |_, window, cx| click(SurfaceStop::Empty, window, cx))
            }
            None => state,
        };
        state.into_any_element()
    }
}

/// The part of one section a frame builds.
struct SectionPart<'a, I> {
    collection: &'a ValidCollection<I>,
    /// The section's place among the shown sections.
    position: usize,
    section: &'a ShownSection,
    /// The built rows, by their place in the section.
    rows: std::ops::Range<usize>,
    /// The section's first row is built, so its header is too.
    with_header: bool,
    size: torchsnap_gadget_ui::ui::RowSize,
}

/// The bounds the markers of one layout reported.
#[derive(Default)]
struct SurfaceParts {
    /// The list's pane of a view without a split.
    pane: Option<gpui::Bounds<gpui::Pixels>>,
    list: Option<gpui::Bounds<gpui::Pixels>>,
    inline: Option<gpui::Bounds<gpui::Pixels>>,
    /// A split's list pane's column, which scrolls.
    column: Option<gpui::Bounds<gpui::Pixels>>,
    /// What stands above a split.
    above: Option<gpui::Bounds<gpui::Pixels>>,
}

/// Char indices as the ui crate takes them.
fn positions(highlights: &[u32]) -> Vec<usize> {
    highlights.iter().map(|index| *index as usize).collect()
}

#[cfg(all(test, feature = "visual-tests"))]
mod screenshots;

#[cfg(test)]
mod hostile_tests;

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
