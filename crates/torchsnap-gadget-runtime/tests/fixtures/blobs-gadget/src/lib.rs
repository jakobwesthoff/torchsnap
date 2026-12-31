// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Blobs Test Gadget
//
// `search` runs one case of the `blobs` interface per query.
// See README.md.
// =========================================================

use std::cell::RefCell;

wit_bindgen::generate!({
    path: "../../../../../gadgets/gadget-sdk/wit",
    world: "gadget",
    generate_all,
});

use exports::torchsnap::gadget::gadget_events::{
    GadgetEvent, GadgetUpdate, Guest as GadgetEventsGuest, StatsRequest, UpdateRequest,
};
use exports::torchsnap::gadget::lifecycle::Guest as LifecycleGuest;
use exports::torchsnap::gadget::query::{
    Guest as QueryGuest, QueryInfo, QueryRequest, QueryResponse,
};
use torchsnap::gadget::tree::Tree;
use torchsnap::gadget::ui_types::Effect;
use torchsnap::host::blobs::{Blob, BlobError};
use torchsnap::host::sql_storage::{self, BeginMode};

struct BlobsGadget;

export!(BlobsGadget);

impl LifecycleGuest for BlobsGadget {
    fn enable() -> Result<(), String> {
        Ok(())
    }

    fn disable() {}
}

const MIB: usize = 1024 * 1024;

/// The content of each blob of `hold` and `cycle`, and how many they make.
const BLOB_BYTES: usize = 128 * 1024;
const BLOBS: usize = 16;

thread_local! {
    /// The blobs the gadget keeps open beyond a call.
    static KEPT: RefCell<Vec<Blob>> = const { RefCell::new(Vec::new()) };
}

fn keep(blob: Blob) {
    KEPT.with_borrow_mut(|kept| kept.push(blob));
}

fn roundtrip() {
    let blob = Blob::new(b"0123456789");
    assert_eq!(blob.size_bytes(), 10);
    for (offset, max_bytes, expected) in
        [(3, 4, "3456"), (8, 4, "89"), (10, 4, ""), (u64::MAX, 4, "")]
    {
        let read = blob.read_at(offset, max_bytes).expect("the blob reads");
        assert_eq!(read, expected.as_bytes(), "{max_bytes} from {offset}");
    }
    let limit = 16 * MIB as u32;
    assert!(blob.read_at(0, limit).is_ok());
    assert!(matches!(
        blob.read_at(0, limit + 1),
        Err(BlobError::TooLarge(named)) if named == u64::from(limit)
    ));
}

/// Writes 2 MiB into the database from one buffer of 64 KiB, copies the
/// stored blob to a second key and reads the end of the copy.
fn store() {
    const PIECES: usize = 32;
    const PIECE: usize = 64 * 1024;
    let database = sql_storage::connection().expect("the database is open");
    let transaction = database.begin(BeginMode::Immediate).expect("begin");
    let writer = transaction.create_blob("written").expect("create");
    let mut piece = vec![0; PIECE];
    for number in 0..PIECES {
        piece.fill(number as u8);
        writer.append(&piece).expect("append");
    }
    writer.finish().expect("finish");
    drop(writer);
    let written = database
        .open_blob("written")
        .expect("open")
        .expect("the blob is there");
    transaction.put_blob("copied", &written).expect("copy");
    assert!(transaction.delete_blob("written").expect("delete"));
    transaction.commit().expect("commit");
    assert_eq!(database.blob_keys(None).expect("list"), ["copied"]);

    let copy = database
        .open_blob("copied")
        .expect("open")
        .expect("the copy is there");
    assert_eq!(copy.size_bytes(), (PIECES * PIECE) as u64);
    let end = copy
        .read_at(copy.size_bytes() - 2, 8)
        .expect("the blob reads");
    assert_eq!(end, [PIECES as u8 - 1; 2]);
}

/// Stores the PNG of the images fixture under the blob key `pic`, once.
fn store_picture() {
    let database = sql_storage::connection().expect("the database is open");
    if database.open_blob("pic").expect("open").is_some() {
        return;
    }
    let transaction = database.begin(BeginMode::Immediate).expect("begin");
    let picture = Blob::new(include_bytes!("../../images-gadget/pic.png"));
    transaction.put_blob("pic", &picture).expect("store");
    transaction.commit().expect("commit");
}

/// An image of the stored blob `pic`.
const STORED_PICTURE: &str = r#"{"image":{"source":{"blob":"pic"},"alt":{"text":"A red picture"}}}"#;

impl QueryGuest for BlobsGadget {
    fn describe() -> QueryInfo {
        QueryInfo {
            prefixes: Vec::new(),
        }
    }

    fn answer(request: QueryRequest) -> QueryResponse {
        let mut inline = None;
        match request.query.as_str() {
            "roundtrip" => roundtrip(),
            // One buffer for every blob, so the gadget's own memory holds
            // one of them and the rest of what it takes is the blobs'.
            "hold" => {
                let bytes = vec![0; BLOB_BYTES];
                for _ in 0..BLOBS {
                    keep(Blob::new(&bytes));
                }
            }
            "cycle" => {
                let bytes = vec![0; BLOB_BYTES];
                for _ in 0..BLOBS {
                    drop(Blob::new(&bytes));
                }
            }
            "keep" => keep(Blob::new(b"kept")),
            "store" => store(),
            "picture" => {
                store_picture();
                inline = Some(format!(
                    r#"{{"key":"stored","title":"Stored","score":500,"content":{STORED_PICTURE}}}"#
                ));
            }
            _ => {}
        }
        QueryResponse {
            results: None,
            inline,
            wake_gadget: false,
        }
    }
}

fn on_setting_changed(_key: String, _value: String) {}

fn shortcut_pressed(id: String) -> Result<Vec<Effect>, String> {
    Err(format!("declares no shortcuts: {id}"))
}

fn execute(_command: String) -> Result<Vec<Effect>, String> {
    Ok(Vec::new())
}

impl GadgetEventsGuest for BlobsGadget {
    // Each case runs the fixture's function for it.
    fn update(request: UpdateRequest) -> Result<GadgetUpdate, String> {
        let events = request.events;
        let mut effects = Vec::new();
        for event in events {
            match event {
                GadgetEvent::Action(command) => effects.extend(execute(command)?),
                GadgetEvent::Shortcut(id) => effects.extend(shortcut_pressed(id)?),
                GadgetEvent::SettingChanged(change) => on_setting_changed(change.key, change.value),
                _ => {}
            }
        }
        Ok(GadgetUpdate {
            effects,
            subscriptions: Vec::new(),
            wake: Vec::new(),
            wake_gadget: false,
        })
    }

    fn stats(_request: StatsRequest) -> Result<Tree, String> {
        Err("gadget events are not wired yet".to_owned())
    }
}

// One view, `pictures`, which shows the stored picture.
impl exports::torchsnap::gadget::ui::Guest for BlobsGadget {
    fn describe() -> Vec<torchsnap::gadget::ui_types::ViewInfo> {
        vec![torchsnap::gadget::ui_types::ViewInfo {
            name: "pictures".to_owned(),
            title: None,
            prefix: None,
            record_frecency: false,
        }]
    }

    fn open(
        _session: u64,
        _request: torchsnap::gadget::ui_types::OpenRequest,
    ) -> Result<torchsnap::gadget::ui_types::ViewUpdate, String> {
        store_picture();
        Ok(view_update(Some(STORED_PICTURE.to_owned())))
    }

    fn update(
        _session: u64,
        _events: Vec<torchsnap::gadget::ui_types::Event>,
        _state: torchsnap::gadget::ui_types::HostState,
    ) -> Result<torchsnap::gadget::ui_types::ViewUpdate, String> {
        Ok(view_update(None))
    }

    fn close(_session: u64) {}
}

fn view_update(render: Option<Tree>) -> torchsnap::gadget::ui_types::ViewUpdate {
    torchsnap::gadget::ui_types::ViewUpdate {
        render,
        images: Vec::new(),
        effects: Vec::new(),
        subscriptions: Vec::new(),
        wake: Vec::new(),
        wake_gadget: false,
    }
}
