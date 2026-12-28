// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `text` and `number` items: a field with a draft, written when it
//! is committed and valid.

use super::{CONTROL_WIDTH, PageSource, PageView, Pos, effective, is_number, is_string, values};
use gpui::{
    AnyElement, App, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    WeakEntity, Window, div,
};
use serde_json::Value;
use torchsnap_base::settings::page::Item;
use torchsnap_ui::controls::FieldFrame;
use torchsnap_ui::text::text_field::{TextField, TextFieldEvent};

/// A text or number item's field and what is known about its draft.
pub(super) struct Field {
    pub(super) entity: Entity<TextField>,
    /// The text the field was last given from the stored value, or last
    /// had accepted. A field whose text differs holds a draft.
    pub(super) synced: String,
    /// Why the draft was not written.
    pub(super) problem: Option<String>,
}

impl PageView {
    /// Writes the draft of `pos` if it holds one that is valid. An
    /// invalid draft stays in the field with its note.
    pub(super) fn commit_field(&mut self, pos: Pos, cx: &mut App) {
        let Some(item) = self.item(pos).cloned() else {
            return;
        };
        let Some(field) = self.fields.get_mut(&pos) else {
            return;
        };
        let draft = field.entity.read(cx).text().to_owned();
        if draft == field.synced && field.problem.is_none() {
            return;
        }
        let parsed = match &item {
            Item::Text { key, .. } => Ok((key, Value::String(draft.clone()))),
            Item::Number {
                key,
                min,
                max,
                integer,
                ..
            } => values::parse_number(&draft, *integer, *min, *max).map(|value| (key, value)),
            _ => return,
        };
        match parsed {
            Ok((key, value)) => {
                field.synced = draft;
                field.problem = None;
                self.source.set_value(key, value, cx);
            }
            Err(note) => field.problem = Some(note),
        }
    }

    pub(super) fn commit_all(&mut self, cx: &mut App) {
        let positions: Vec<Pos> = self.fields.keys().copied().collect();
        for pos in positions {
            self.commit_field(pos, cx);
        }
    }

    pub(super) fn on_field_event(
        &mut self,
        pos: Pos,
        event: TextFieldEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            TextFieldEvent::Submitted | TextFieldEvent::Blurred => self.commit_field(pos, cx),
            TextFieldEvent::Changed => {
                if let Some(field) = self.fields.get_mut(&pos) {
                    field.problem = None;
                }
            }
        }
        cx.notify();
    }

    /// Puts the stored value back into the field. Reports whether there
    /// was a draft or a note to throw away.
    pub(super) fn restore_field(
        &mut self,
        pos: Pos,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(item) = self.item(pos).cloned() else {
            return false;
        };
        let stored = stored_text(&*self.source, &item, cx);
        let Some(field) = self.fields.get_mut(&pos) else {
            return false;
        };
        let dirty = field.entity.read(cx).text() != field.synced || field.problem.is_some();
        field.synced = stored.clone();
        field.problem = None;
        field
            .entity
            .update(cx, |field, cx| field.set_text(&stored, window, cx));
        dirty
    }

    /// Shows a changed stored value in every field that holds no draft.
    pub(super) fn sync_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let positions: Vec<Pos> = self.fields.keys().copied().collect();
        for pos in positions {
            let Some(item) = self.item(pos).cloned() else {
                continue;
            };
            let stored = stored_text(&*self.source, &item, cx);
            let Some(field) = self.fields.get_mut(&pos) else {
                continue;
            };
            let holds_draft = field.entity.read(cx).text() != field.synced;
            if holds_draft || stored == field.synced {
                continue;
            }
            field.synced = stored.clone();
            field.problem = None;
            field
                .entity
                .update(cx, |field, cx| field.set_text(&stored, window, cx));
        }
    }

    /// The control of a text or number item: the field in its frame, and
    /// the Escape key that gives the stored value back while the field is
    /// on.
    pub(super) fn field_control(
        &self,
        pos: Pos,
        field: &Field,
        off: bool,
        weak: WeakEntity<Self>,
    ) -> AnyElement {
        let frame = FieldFrame::new(field.entity.clone())
            .width(CONTROL_WIDTH)
            .invalid(field.problem.is_some());
        let mut control = div().child(frame);
        if !off {
            control = control.on_key_down(move |event, window, cx| {
                let keystroke = &event.keystroke;
                if keystroke.key != "escape" || keystroke.modifiers.modified() {
                    return;
                }
                let restored = weak
                    .update(cx, |this, cx| {
                        let restored = this.restore_field(pos, window, cx);
                        cx.notify();
                        restored
                    })
                    .unwrap_or(false);
                // An Escape with nothing to give back is the window's.
                if restored {
                    cx.stop_propagation();
                }
            });
        }
        control.into_any_element()
    }
}

/// The text a text or number item's field starts from and returns to.
pub(super) fn stored_text(source: &dyn PageSource, item: &Item, cx: &App) -> String {
    match item {
        Item::Text { key, .. } => values::read_text(effective(source, key, is_string, cx).as_ref()),
        Item::Number { key, .. } => {
            values::read_number_text(effective(source, key, is_number, cx).as_ref())
        }
        _ => String::new(),
    }
}

#[cfg(test)]
impl PageView {
    pub(crate) fn field(&self, pos: Pos) -> Entity<TextField> {
        self.fields[&pos].entity.clone()
    }

    pub(crate) fn problem(&self, pos: Pos) -> Option<String> {
        self.fields.get(&pos)?.problem.clone()
    }
}
