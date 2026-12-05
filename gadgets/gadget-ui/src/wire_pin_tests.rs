// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Pins the bytes of the wire table: one tree per node kind with every
//! optional field at its default and one with every field set, plus the
//! results, catalog and inline roots. The table is compared with the file
//! `wire_pin.golden`, written from the code before the serde declarations
//! replaced the hand-written prop lists, so a change of a prop name, its
//! order, its value kind or an omitted default fails here.
//!
//! The tree is built through the public builders and encoded the way a
//! gadget does. Run with `UPDATE_WIRE_PIN=1` to write the file.

use crate::Icon;
use crate::model;
use crate::ui::{self, Accessory, Cell, FactValue, Tone};
use crate::wire::WireTree;
use crate::{Action, Never, Slot};

const GOLDEN: &str = include_str!("wire_pin.golden");

type Message = &'static str;

fn messages(message: &Message) -> Result<String, String> {
    Ok((*message).to_owned())
}

fn content(node: impl Into<ui::Node<Never>>) -> WireTree {
    node.into().encode()
}

fn view(node: impl Into<ui::Node<Message>>) -> WireTree {
    node.into()
        .encode_with(messages)
        .expect("the test messages encode")
}

/// A row with every field set, all six slots filled, one destructive.
fn full_item(key: &str) -> ui::Item<Message> {
    ui::item(key, "Title")
        .subtitle("Subtitle")
        .icon(Icon::Emoji("x".into()))
        .keywords(["one", "two"])
        .title_highlights(vec![0, 1])
        .subtitle_highlights(vec![2])
        .accessory(Accessory::text("t"))
        .accessory(Accessory::time(1_700_000_000))
        .accessory(Accessory::badge("b", Tone::Danger))
        .accessory(Accessory::labelled_icon(
            Icon::HeroIcon("bolt".into()),
            "bolt",
        ))
        .cell(Cell::icon(Icon::AppIcon("com.example".into())))
        .primary("Open", "primary")
        .secondary("More", "secondary")
        .copy(Action::labeled("Copy it", "copy").destructive())
        .reveal("reveal")
        .delete(Action::new("delete").destructive())
        .open_settings("settings")
}

fn trees() -> Vec<(&'static str, WireTree)> {
    let rows = ["a", "b", "c"];
    let section_rows = ["d", "e"];
    vec![
        ("stack default", content(ui::vstack())),
        (
            "stack full",
            content(
                ui::hstack()
                    .key("s")
                    .gap(ui::Gap::Large)
                    .align(ui::Align::Stretch)
                    .child(ui::text("a"))
                    .child(ui::spacer()),
            ),
        ),
        (
            "group default",
            content(ui::group("G").child(ui::divider())),
        ),
        ("divider", content(ui::divider().key("d"))),
        ("spacer", content(ui::spacer())),
        ("text default", content(ui::text("t"))),
        (
            "text full",
            content(
                ui::text("t")
                    .key("k")
                    .mono()
                    .danger()
                    .highlights(vec![0, 2])
                    .max_lines(3),
            ),
        ),
        (
            "icon default",
            content(ui::icon(Icon::HeroIcon("bolt".into()))),
        ),
        (
            "icon full",
            content(
                ui::icon(Icon::DataUrl("data:x".into()))
                    .small()
                    .accent()
                    .label("l")
                    .key("i"),
            ),
        ),
        ("badge default", content(ui::badge("b"))),
        ("badge full", content(ui::badge("b").success().key("k"))),
        (
            "facts empty",
            content(ui::facts(Vec::<(String, FactValue)>::new())),
        ),
        (
            "facts full",
            content(ui::facts([
                ("a", FactValue::from("x")),
                ("b", FactValue::from(ui::time(5).date())),
                ("c", FactValue::from(ui::time(6).date_time())),
                ("d", FactValue::from(ui::time(7))),
            ])),
        ),
        ("progress default", content(ui::progress("p"))),
        ("progress full", content(ui::progress("p").fraction(0.25))),
        (
            "progress nan",
            content(ui::progress("p").fraction(f64::NAN)),
        ),
        (
            "progress infinite",
            content(ui::progress("p").fraction(f64::INFINITY)),
        ),
        ("time default", content(ui::time(10))),
        ("time negative", content(ui::time(-1).date())),
        ("time full", content(ui::time(i64::MAX).date_time())),
        ("code default", content(ui::code("c"))),
        ("code wrap", content(ui::code("c").wrap(true).key("k"))),
        ("markdown", content(ui::markdown("# m").key("k"))),
        (
            "image asset",
            content(ui::image(
                ui::ImageRef::asset("a.png"),
                ui::Alt::text("alt"),
            )),
        ),
        (
            "image bytes decorative cover",
            content(
                ui::image(
                    ui::ImageRef::bytes("k", vec![1u8, 2]),
                    ui::Alt::decorative(),
                )
                .fit(ui::ImageFit::Cover),
            ),
        ),
        (
            "image key",
            content(ui::image(ui::ImageRef::key("k"), ui::Alt::text("alt"))),
        ),
        ("scroll", content(ui::scroll("s", ui::code("c")))),
        ("view list default", view(ui::vstack().child(ui::list("L")))),
        (
            "view list full",
            view(
                ui::vstack().child(ui::status("ready")).child(
                    ui::list("L")
                        .key("list")
                        .rows(ui::RowSize::Triple)
                        .initial("a")
                        .filter_matcher()
                        .loading(true)
                        .empty(
                            ui::empty("Nothing")
                                .description("d")
                                .icon(Icon::Emoji("e".into()))
                                .action("Go", "empty"),
                        )
                        .items(&rows, |row| *row, |row| full_item(row))
                        .section("S", &section_rows, |row| *row, |row| ui::item(*row, *row)),
                ),
            ),
        ),
        (
            "view grid",
            view(ui::vstack().child(
                ui::grid("G", ui::CellSize::Large, ui::Aspect::Landscape).items(
                    &rows,
                    |row| *row,
                    |row| ui::item(*row, *row).cell(Cell::icon(Icon::Emoji("e".into()))),
                ),
            )),
        ),
        (
            "view split detail",
            view(ui::with_detail(
                ui::list("L").items(&rows, |row| *row, |row| ui::item(*row, *row)),
                Some(ui::detail("a", ui::markdown("m"))),
            )),
        ),
        (
            "view split without detail",
            view(ui::with_detail(ui::list("L"), None)),
        ),
        (
            "inline root",
            ui::inline("k", "Title", ui::content::value("v", "c"))
                .primary("Open", "p")
                .scored(500)
                .encode_with(messages)
                .expect("the test messages encode"),
        ),
    ]
}

fn results() -> Vec<(&'static str, WireTree)> {
    let scored = vec![
        full_item("a").scored(900),
        ui::item("b", "B").scored(0),
        ui::item::<Message>("c", "C").scored(u32::MAX),
    ];
    let entries = vec![full_item("a"), ui::item("b", "B")];
    vec![
        ("results", model::encode_results(&scored, messages).tree),
        ("catalog", model::encode_catalog(&entries, messages).tree),
    ]
}

fn rendered() -> String {
    let mut out = String::new();
    for (name, tree) in trees().into_iter().chain(results()) {
        out.push_str(&format!("== {name}\n{tree:#?}\n"));
    }
    out
}

#[test]
fn the_wire_table_is_what_the_golden_file_holds() {
    let rendered = rendered();
    if std::env::var_os("UPDATE_WIRE_PIN").is_some() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/wire_pin.golden");
        std::fs::write(path, &rendered).expect("the golden file is writable");
        return;
    }
    assert!(
        rendered == GOLDEN,
        "the wire table changed; run with UPDATE_WIRE_PIN=1 only when the change is meant"
    );
}

#[test]
fn a_nan_fraction_survives_the_table_as_nan() {
    let wire = content(ui::progress("p").fraction(f64::NAN));
    let fraction = wire.nodes[0]
        .props
        .iter()
        .find(|prop| prop.name == "fraction")
        .expect("a fraction is written");
    assert!(matches!(fraction.value, crate::Value::Float(f) if f.is_nan()));
}

#[test]
fn every_slot_is_named_in_the_golden_file() {
    for slot in [
        Slot::Primary,
        Slot::Secondary,
        Slot::Copy,
        Slot::Reveal,
        Slot::Delete,
        Slot::OpenSettings,
    ] {
        assert!(
            GOLDEN.contains(&format!("action.{}.command", slot.wire_name())),
            "the golden file holds no {} command",
            slot.wire_name()
        );
    }
}
