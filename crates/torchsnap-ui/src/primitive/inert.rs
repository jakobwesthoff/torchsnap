// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The owner of a tree that only shows. See [`TreeElement::inert`](super::TreeElement::inert).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui::ElementId;
use torchsnap_markdown::Document;
use torchsnap_ui_kit::text::Block;

use super::{ActionableState, TreeOwner};
use crate::text::time_format::{Now, SystemClock, TimeSource as _};

/// The documents an inert tree parsed from its markdown, by node path.
/// A frame builds a new [`Inert`], so the cache lives in GPUI's keyed
/// state under [`documents_id`] and every frame of the tree shares it.
#[derive(Clone, Default)]
pub(super) struct DocumentCache {
    parsed: Rc<RefCell<HashMap<String, Parsed>>>,
}

/// A document and the source it was parsed from.
struct Parsed {
    source: Block,
    document: Arc<Document>,
}

impl DocumentCache {
    /// The document of the markdown at `path`, parsed again only when its
    /// `source` is not the one parsed last for that path.
    pub(super) fn document(&self, path: &str, source: &Block) -> Arc<Document> {
        let mut parsed = self.parsed.borrow_mut();
        if let Some(kept) = parsed.get(path)
            && kept.source == *source
        {
            return Arc::clone(&kept.document);
        }
        let document = Arc::new(torchsnap_markdown::parse(source));
        parsed.insert(
            path.to_owned(),
            Parsed {
                source: source.clone(),
                document: Arc::clone(&document),
            },
        );
        document
    }

    /// Every document held, in no order.
    #[cfg(test)]
    pub(super) fn documents(&self) -> Vec<Arc<Document>> {
        let parsed = self.parsed.borrow();
        parsed
            .values()
            .map(|kept| Arc::clone(&kept.document))
            .collect()
    }
}

/// The id of the keyed state that holds the cache of the inert tree under
/// `root`. GPUI drops the state in the first frame the tree is not drawn,
/// so the cache lives as long as the tree shows.
pub(super) fn documents_id(root: &str) -> ElementId {
    ElementId::Name(format!("{root}#inert-documents").into())
}

/// A tree owner that runs, selects, loads and opens nothing. A tree that
/// comes without its markdown parsed gets it parsed here, so its text
/// shows.
pub(super) struct Inert {
    pub(super) documents: DocumentCache,
}

impl<A> TreeOwner<A> for Inert {
    fn actionable_state(&self, _: &str) -> ActionableState {
        ActionableState::default()
    }

    fn document(&self, path: &str, source: &Block) -> Option<Arc<Document>> {
        Some(self.documents.document(path, source))
    }

    fn now(&self) -> Now {
        SystemClock.now()
    }
}

#[cfg(test)]
#[path = "inert_tests.rs"]
mod tests;
