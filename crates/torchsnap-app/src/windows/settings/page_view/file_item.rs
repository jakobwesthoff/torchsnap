// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A `file` item: a file the user picks for a gadget.
//!
//! The row shows the name of the chosen file, or "No file chosen", with the
//! button that opens the system's file panel and, once a file is chosen, a
//! Remove button. The panel cannot filter by extension, so the page checks
//! the pick against the item's list (`Item::accepts_file_name`) and says
//! so under the row when it does not fit.
//!
//! A good pick is copied by the page's source, off the main thread, and only
//! then does the page write the setting: a record of the pick, which the
//! gadget hears of through the usual setting-changed event. A copy that
//! fails keeps the old copy and the old setting. Remove writes the empty
//! string, the key's default, and deletes the copy.

use std::path::PathBuf;

use gpui::{
    AnyElement, App, Context, ElementId, IntoElement as _, ParentElement as _, PathPromptOptions,
    Styled as _, Task, WeakEntity, div, px,
};
use serde_json::Value;
use torchsnap_core::settings::page::Item;
use torchsnap_ui::a11y_text;
use torchsnap_ui::controls::Button;
use torchsnap_ui::flex::h_flex;
use torchsnap_ui::prelude::*;
use torchsnap_ui::text::label::ScaleStyled;
use torchsnap_ui::theme::{self, Metrics};
use torchsnap_ui_kit::components::ButtonKind;
use torchsnap_ui_kit::tokens::TextSize;

use super::{PageView, Pos, control, note_under, row, values};
use crate::ports::PortError;
use crate::ports::gadgets::PickedFile;

/// The caption of the button that opens the file panel when the item sets
/// none.
const PICK_CAPTION: &str = "Choose File…";

/// The width the name of the file may take in its row.
const NAME_WIDTH: f32 = 220.0;

/// One file item's state.
#[derive(Default)]
pub(super) struct FileBlock {
    /// A pick is being copied.
    copying: bool,
    /// Why the last pick or removal did not go through.
    error: Option<String>,
    /// The panel, the copy or the removal that runs.
    task: Option<Task<()>>,
}

impl PageView {
    /// The row of a `file` item and, when there is something to say, a note
    /// under it.
    pub(super) fn file_elements(
        &self,
        pos: Pos,
        item: &Item,
        off: bool,
        weak: WeakEntity<Self>,
        cx: &App,
    ) -> Vec<AnyElement> {
        let Item::File {
            label,
            description,
            button,
            ..
        } = item
        else {
            return Vec::new();
        };
        let block = self.files.get(&pos);
        let copying = block.is_some_and(|block| block.copying);
        let (shown, chosen) = self.file_status(pos, cx);
        let palette = theme::palette(cx);
        let color = if chosen && !copying {
            palette.text
        } else {
            palette.text_secondary
        };
        let name = div()
            .max_w(px(NAME_WIDTH))
            .overflow_hidden()
            .text_ellipsis()
            .whitespace_nowrap()
            .text_scale_size(TextSize::Md, &torchsnap_ui::theme::metrics(cx))
            .text_color(color)
            .child(a11y_text::text(
                &ElementId::from(self.element_id(pos, "file-name")),
                "text",
                shown,
            ));

        let pick = {
            let weak = weak.clone();
            let caption = button.as_deref().unwrap_or(PICK_CAPTION).to_owned();
            Button::new(self.element_id(pos, "file-pick"), caption)
                .kind(ButtonKind::Outline)
                .small()
                .disabled(off || copying)
                .on_click(move |_, cx| {
                    torchsnap_ui::released::ignore_released(
                        weak.update(cx, |this, cx| this.pick_file(pos, cx)),
                    );
                })
        };

        let mut controls = h_flex().gap(Metrics::space(2.0)).items_center();
        controls = controls
            .child(super::selected_as(
                format!("file-name-{}-{}", pos.0, pos.1),
                name,
            ))
            .child(super::selected_as(
                format!("file-pick-{}-{}", pos.0, pos.1),
                pick,
            ));
        if chosen && !copying {
            let remove = Button::new(self.element_id(pos, "file-remove"), "Remove")
                .kind(ButtonKind::Quiet)
                .small()
                .disabled(off)
                .on_click(move |_, cx| {
                    torchsnap_ui::released::ignore_released(
                        weak.update(cx, |this, cx| this.remove_picked_file(pos, cx)),
                    );
                });
            controls = controls.child(super::selected_as(
                format!("file-remove-{}-{}", pos.0, pos.1),
                remove,
            ));
        }

        let mut elements = vec![
            row(
                self.element_id(pos, "row"),
                label,
                description,
                control(pos, controls),
                off,
            )
            .into_any_element(),
        ];
        if let Some(error) = block.and_then(|block| block.error.clone()) {
            elements.push(note_under(
                format!("file-error-{}-{}", pos.0, pos.1),
                self.element_id(pos, "file-error"),
                error,
                palette.danger_text,
            ));
        }
        elements
    }

    /// What the row says of the file, and whether one is chosen.
    fn file_status(&self, pos: Pos, cx: &App) -> (String, bool) {
        let Some(Item::File { key, .. }) = self.item(pos) else {
            return (String::new(), false);
        };
        if self.files.get(&pos).is_some_and(|block| block.copying) {
            return ("Copying…".to_owned(), self.is_chosen(key, cx));
        }
        let stored = self.source.value(key, cx);
        match values::read_file_name(stored.as_ref()) {
            Some(name) => (name.to_owned(), true),
            None => ("No file chosen".to_owned(), false),
        }
    }

    fn is_chosen(&self, key: &str, cx: &App) -> bool {
        let stored = self.source.value(key, cx);
        values::read_file_name(stored.as_ref()).is_some()
    }

    /// Opens the system's file panel for the item at `pos`.
    fn pick_file(&mut self, pos: Pos, cx: &mut Context<Self>) {
        let Some(Item::File { button, .. }) = self.item(pos) else {
            return;
        };
        if self.files.get(&pos).is_some_and(|block| block.copying) {
            return;
        }
        let caption = button.clone().unwrap_or_else(|| PICK_CAPTION.to_owned());
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(caption.into()),
        });
        let block = self.files.entry(pos).or_default();
        block.task = Some(cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            torchsnap_ui::released::ignore_released(
                this.update(cx, |this, cx| this.file_picked(pos, path, cx)),
            );
        }));
    }

    /// Checks the pick against the item's extensions and starts its copy.
    pub(crate) fn file_picked(&mut self, pos: Pos, path: PathBuf, cx: &mut Context<Self>) {
        let Some(item) = self.item(pos).cloned() else {
            return;
        };
        let Item::File {
            key, extensions, ..
        } = &item
        else {
            return;
        };
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let block = self.files.entry(pos).or_default();
        if !item.accepts_file_name(&name) {
            block.error = Some(format!(
                "{name} is not a {} file.",
                values::extension_list(extensions)
            ));
            block.task = None;
            cx.notify();
            return;
        }
        block.error = None;
        block.copying = true;
        let copying = self.source.store_file(key, path, cx);
        let block = self.files.entry(pos).or_default();
        block.task = Some(cx.spawn(async move |this, cx| {
            let stored = copying.await;
            torchsnap_ui::released::ignore_released(
                this.update(cx, |this, cx| this.file_stored(pos, stored, cx)),
            );
        }));
        cx.notify();
    }

    /// Writes the setting once the copy is in place.
    fn file_stored(
        &mut self,
        pos: Pos,
        stored: Result<PickedFile, PortError>,
        cx: &mut Context<Self>,
    ) {
        let key = match self.item(pos) {
            Some(Item::File { key, .. }) => key.clone(),
            _ => return,
        };
        let block = self.files.entry(pos).or_default();
        block.copying = false;
        block.task = None;
        match stored {
            Ok(picked) => {
                block.error = None;
                let current = self.source.value(&key, cx);
                let record = values::pick_record(&picked, current.as_ref());
                self.source.set_value(&key, record, cx);
            }
            Err(error) => {
                block.error = Some(format!("The file could not be copied: {error}"));
            }
        }
        cx.notify();
    }

    /// Clears the setting and deletes the copy.
    fn remove_picked_file(&mut self, pos: Pos, cx: &mut Context<Self>) {
        let key = match self.item(pos) {
            Some(Item::File { key, .. }) => key.clone(),
            _ => return,
        };
        if self.files.get(&pos).is_some_and(|block| block.copying) {
            return;
        }
        // The setting goes first: the gadget stops reading the copy before
        // it is deleted.
        self.source
            .set_value(&key, Value::String(String::new()), cx);
        let removing = self.source.remove_file(&key, cx);
        let block = self.files.entry(pos).or_default();
        block.error = None;
        block.task = Some(cx.spawn(async move |this, cx| {
            let removed = removing.await;
            torchsnap_ui::released::ignore_released(this.update(cx, |this, cx| {
                let block = this.files.entry(pos).or_default();
                block.task = None;
                if let Err(error) = removed {
                    block.error = Some(format!(
                        "The file is removed from the settings, but its copy could not be deleted: {error}"
                    ));
                }
                cx.notify();
            }));
        }));
        cx.notify();
    }
}

/// The accessors the view tests read.
#[cfg(test)]
impl PageView {
    pub(crate) fn file_error(&self, pos: Pos) -> Option<String> {
        self.files.get(&pos)?.error.clone()
    }

    /// The text the row of the item at `pos` shows for its file.
    pub(crate) fn file_text(&self, pos: Pos, cx: &App) -> String {
        self.file_status(pos, cx).0
    }

    pub(crate) fn is_copying(&self, pos: Pos) -> bool {
        self.files.get(&pos).is_some_and(|block| block.copying)
    }
}

#[cfg(test)]
#[path = "file_item_tests.rs"]
mod tests;
