// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The element that paints a [`TextField`](super::TextField): it shapes
//! the line, draws the selection and the cursor and registers the field as
//! the window's receiver of typed text.

use gpui::{
    App, Bounds, ContentMask, ElementId, ElementInputHandler, Entity, GlobalElementId,
    InspectorElementId, LayoutId, PaintQuad, Pixels, ShapedLine, Style, TextRun, Window, fill,
    point, px, relative, size,
};

use super::TextField;
use super::a11y::{LineMeasure, should_measure};
use crate::theme;

const CURSOR_WIDTH: Pixels = px(1.5);

pub(super) struct TextElement {
    pub(super) field: Entity<TextField>,
}

pub(super) struct Prepaint {
    line: ShapedLine,
    selection: Option<PaintQuad>,
    cursor: Option<PaintQuad>,
    scroll_x: Pixels,
}

impl gpui::Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = Prepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Prepaint {
        let palette = theme::palette(cx);
        let field = self.field.read(cx);
        let state = &field.state;
        let style = window.text_style();
        let preview = field.preview(window, cx);
        let is_placeholder = preview.is_none() && state.text().is_empty();

        let (display_text, color) = field.display(preview.as_ref(), &palette, style.color);
        let preview_len = preview.as_ref().map(|preview| preview.len());
        let runs = field.runs(TextRun {
            len: display_text.len(),
            font: style.font(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        });

        let font_size = style.font_size.to_pixels(window.rem_size());
        let line = window
            .text_system()
            .shape_line(display_text, font_size, &runs, None);

        // Keep the cursor inside the visible width. The placeholder never
        // scrolls.
        let cursor_x = line.x_for_index(if is_placeholder {
            0
        } else if let Some(end) = preview_len {
            end
        } else {
            field.shown_offset(state.cursor())
        });
        let visible = bounds.size.width - CURSOR_WIDTH;
        let mut scroll_x = if is_placeholder {
            px(0.)
        } else {
            field.scroll_x
        };
        if cursor_x - scroll_x > visible {
            scroll_x = cursor_x - visible;
        }
        if cursor_x < scroll_x {
            scroll_x = cursor_x;
        }
        if scroll_x < px(0.) {
            scroll_x = px(0.);
        }

        let selection = state.selection();
        let selection = field.shown_offset(selection.start)..field.shown_offset(selection.end);
        let selection =
            (!is_placeholder && preview.is_none() && !selection.is_empty()).then(|| {
                fill(
                    Bounds::from_corners(
                        point(
                            bounds.left() - scroll_x + line.x_for_index(selection.start),
                            bounds.top(),
                        ),
                        point(
                            bounds.left() - scroll_x + line.x_for_index(selection.end),
                            bounds.bottom(),
                        ),
                    ),
                    palette.text_selection,
                )
            });
        let show_cursor = field.cursor_visible
            && !field.disabled
            && field.focus_handle.is_focused(window)
            && (preview.is_some() || !state.has_selection());
        let cursor = show_cursor.then(|| {
            fill(
                Bounds::new(
                    point(bounds.left() - scroll_x + cursor_x, bounds.top()),
                    size(CURSOR_WIDTH, bounds.size.height),
                ),
                style.color,
            )
        });

        Prepaint {
            line,
            selection,
            cursor,
            scroll_x,
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        prepaint: &mut Prepaint,
        window: &mut Window,
        cx: &mut App,
    ) {
        // Registers the field as the window's text receiver for the next
        // frame. Without it typed characters and the IME never reach the
        // entity, which is how a disabled field ignores them.
        let (focus_handle, disabled) = {
            let field = self.field.read(cx);
            (field.focus_handle.clone(), field.disabled)
        };
        if !disabled {
            window.handle_input(
                &focus_handle,
                ElementInputHandler::new(bounds, self.field.clone()),
                cx,
            );
        }

        let a11y_active = window.is_a11y_active();
        let line = prepaint.line.clone();
        let selection = prepaint.selection.take();
        let cursor = prepaint.cursor.take();
        let origin = point(bounds.left() - prepaint.scroll_x, bounds.top());
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            if let Some(selection) = selection {
                window.paint_quad(selection);
            }
            line.paint(
                origin,
                window.line_height(),
                gpui::TextAlign::Left,
                None,
                window,
                cx,
            )
            .expect("the line was shaped by this window's text system");
            if let Some(cursor) = cursor {
                window.paint_quad(cursor);
            }
        });

        let scroll_x = prepaint.scroll_x;
        let scale = window.scale_factor();
        self.field.update(cx, |field, _| {
            *field.a11y_measure.borrow_mut() =
                should_measure(a11y_active, field.masked).then(|| LineMeasure {
                    line: line.clone(),
                    bounds,
                    scroll_x,
                    scale,
                });
            field.last_layout = Some(line);
            field.last_bounds = Some(bounds);
            field.scroll_x = scroll_x;
        });
    }
}
