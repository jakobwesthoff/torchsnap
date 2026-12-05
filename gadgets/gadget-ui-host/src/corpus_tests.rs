// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The corpus of hand-written rows: a search response with only what is
//! required and one with every field. The host decodes each, and the
//! decoder's bounds hold the largest. Trees of primitives are covered by
//! `primitive_check_tests`, the fullest `div` among them.

use std::path::{Path, PathBuf};

use torchsnap_gadget_ui::model::{Results, TreeJson};

use crate::decode::{
    ELEMENTS_PER_LIST_ELEMENT, MAX_ELEMENTS_PER_NODE, MAX_OBJECTS_PER_NODE, decode, measure,
};
use crate::model::Caps;

fn corpus_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("corpus")
}

/// The files of `dir` and their text, in name order.
fn trees(dir: &Path) -> Vec<(String, String)> {
    let mut files: Vec<(String, String)> = std::fs::read_dir(dir)
        .unwrap_or_else(|error| panic!("read {}: {error}", dir.display()))
        .map(|entry| {
            let path = entry.expect("a directory entry").path();
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .expect("a UTF-8 name")
                .to_owned();
            (name, std::fs::read_to_string(&path).expect("a tree file"))
        })
        .collect();
    files.sort();
    files
}

/// The nodes of a response of the corpus, which must decode.
fn nodes_of(name: &str, text: &str) -> usize {
    decode::<Results<String>>(&TreeJson::from_json(text), "results", &Caps::HOST)
        .unwrap_or_else(|refusal| panic!("{name} decodes: {refusal}"))
        .wire_nodes()
}

#[test]
fn the_host_decodes_every_tree_of_the_live_corpus() {
    let files = trees(&corpus_dir());
    assert_eq!(files.len(), 2, "the minimal and the maximal response");
    for (name, text) in files {
        nodes_of(&name, &text);
    }
}

/// The bounds of the pre-scan hold the largest tree of the corpus. A new
/// optional object in a kind raises the count per node; this test fails
/// when the constants of the decoder are below what the corpus needs.
#[test]
fn the_prescan_bounds_hold_every_tree_of_the_corpus() {
    for (name, text) in trees(&corpus_dir()) {
        let nodes = nodes_of(&name, &text);
        let (objects, elements) = measure(&text);
        assert!(
            objects <= MAX_OBJECTS_PER_NODE * nodes,
            "{name}: {objects} objects for {nodes} nodes"
        );
        assert!(
            elements <= (MAX_ELEMENTS_PER_NODE + ELEMENTS_PER_LIST_ELEMENT) * nodes,
            "{name}: {elements} elements for {nodes} nodes"
        );
    }
}
