// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of the display builders, [`ui::Inline`] and the layout table.

use crate::model;
use crate::model::Kind;
use crate::ui::{self, Align, Axis, FactValue, Gap, IconSize, TextStyle, Tone};
use crate::{Never, QueryResponse};
use torchsnap_ui_kit::{Action, Icon, Slot};

fn kind_of<M>(node: &ui::Node<M>) -> &Kind<M> {
    node.kind()
}

#[test]
fn a_text_has_body_style_and_normal_tone_by_default() {
    let node: ui::Node<Never> = ui::text("Hello").into();
    let Kind::Text(text) = kind_of(&node) else {
        panic!("expected a text, got {node:?}");
    };
    assert_eq!(text.content, "Hello");
    assert_eq!(text.style, TextStyle::Body);
    assert_eq!(text.tone, Tone::Normal);
    assert!(text.highlights.is_empty());
    assert_eq!(text.max_lines, None);
    assert_eq!(node.key(), None);
}

#[test]
fn every_text_modifier_sets_its_field() {
    let cases: Vec<(ui::Text, TextStyle)> = vec![
        (ui::text("a").body(), TextStyle::Body),
        (ui::text("a").caption(), TextStyle::Caption),
        (ui::text("a").title(), TextStyle::Title),
        (ui::text("a").display(), TextStyle::Display),
        (ui::text("a").mono(), TextStyle::Mono),
    ];
    for (builder, style) in cases {
        let node: ui::Node<Never> = builder.into();
        let Kind::Text(text) = kind_of(&node) else {
            panic!("expected a text");
        };
        assert_eq!(text.style, style);
    }

    let tones: Vec<(ui::Text, Tone)> = vec![
        (ui::text("a").tone(Tone::Accent), Tone::Accent),
        (ui::text("a").muted(), Tone::Muted),
        (ui::text("a").accent(), Tone::Accent),
        (ui::text("a").success(), Tone::Success),
        (ui::text("a").warning(), Tone::Warning),
        (ui::text("a").danger(), Tone::Danger),
    ];
    for (builder, tone) in tones {
        let node: ui::Node<Never> = builder.into();
        let Kind::Text(text) = kind_of(&node) else {
            panic!("expected a text");
        };
        assert_eq!(text.tone, tone);
    }

    let node: ui::Node<Never> = ui::text("abc")
        .highlights(vec![0, 2])
        .max_lines(3)
        .key("t")
        .into();
    let Kind::Text(text) = kind_of(&node) else {
        panic!("expected a text");
    };
    assert_eq!(text.highlights, [0, 2]);
    assert_eq!(text.max_lines, Some(3));
    assert_eq!(node.key(), Some("t"));
}

#[test]
fn stacks_collect_children_and_carry_gap_and_alignment() {
    let node: ui::Node<Never> = ui::vstack()
        .gap(Gap::Large)
        .align(Align::Center)
        .child(ui::text("a"))
        .children([ui::text("b"), ui::text("c")])
        .into();
    let Kind::Stack(stack) = kind_of(&node) else {
        panic!("expected a stack");
    };
    assert_eq!(stack.axis, Axis::Vertical);
    assert_eq!(stack.gap, Gap::Large);
    assert_eq!(stack.align, Align::Center);
    assert_eq!(stack.children.len(), 3);

    let row: ui::Node<Never> = ui::hstack().into();
    let Kind::Stack(row) = kind_of(&row) else {
        panic!("expected a stack");
    };
    assert_eq!(row.axis, Axis::Horizontal);
    assert_eq!(row.gap, Gap::Small);
    assert_eq!(row.align, Align::Start);
    assert!(row.children.is_empty());
}

#[test]
fn gaps_have_fixed_point_values() {
    assert_eq!(Gap::None.points(), 0.0);
    assert_eq!(Gap::Small.points(), 4.0);
    assert_eq!(Gap::Medium.points(), 8.0);
    assert_eq!(Gap::Large.points(), 16.0);
}

#[test]
fn divider_and_spacer_have_no_fields() {
    let divider: ui::Node<Never> = ui::divider().into();
    assert!(matches!(kind_of(&divider), Kind::Divider(_)));
    let spacer: ui::Node<Never> = ui::spacer().key("s").into();
    assert!(matches!(kind_of(&spacer), Kind::Spacer(_)));
    assert_eq!(spacer.key(), Some("s"));
}

#[test]
fn icon_badge_progress_and_time_carry_their_fields() {
    let icon: ui::Node<Never> = ui::icon(Icon::Emoji("x".into())).small().danger().into();
    let Kind::Icon(icon) = kind_of(&icon) else {
        panic!("expected an icon");
    };
    assert_eq!(icon.icon, Icon::Emoji("x".into()));
    assert_eq!(icon.size, IconSize::Small);
    assert_eq!(icon.tone, Tone::Danger);

    let badge: ui::Node<Never> = ui::badge("New").success().into();
    let Kind::Badge(badge) = kind_of(&badge) else {
        panic!("expected a badge");
    };
    assert_eq!(badge.label, "New");
    assert_eq!(badge.tone, Tone::Success);

    let bar: ui::Node<Never> = ui::progress("Disk").fraction(0.25).into();
    let Kind::Progress(bar) = kind_of(&bar) else {
        panic!("expected a progress");
    };
    assert_eq!(bar.label, "Disk");
    assert_eq!(bar.fraction, Some(0.25));

    let indeterminate: ui::Node<Never> = ui::progress("Wait").into();
    let Kind::Progress(indeterminate) = kind_of(&indeterminate) else {
        panic!("expected a progress");
    };
    assert_eq!(indeterminate.fraction, None);

    let time: ui::Node<Never> = ui::time(1_700_000_000).date_time().into();
    let Kind::Time(time) = kind_of(&time) else {
        panic!("expected a time");
    };
    assert_eq!(time.unix_seconds, 1_700_000_000);
    assert_eq!(time.style, ui::TimeStyle::DateTime);
    for (builder, style) in [
        (ui::time(0), ui::TimeStyle::Relative),
        (ui::time(0).date(), ui::TimeStyle::Date),
        (ui::time(0).date_time().relative(), ui::TimeStyle::Relative),
    ] {
        let node: ui::Node<Never> = builder.into();
        let Kind::Time(time) = kind_of(&node) else {
            panic!("expected a time");
        };
        assert_eq!(time.style, style);
    }
}

#[test]
fn facts_take_text_and_time_values() {
    let node: ui::Node<Never> = ui::facts([
        ("Name", FactValue::from("Ada")),
        ("Owner", FactValue::from(String::from("Grace"))),
        ("Seen", FactValue::from(ui::time(5).date())),
    ])
    .into();
    let Kind::Facts(facts) = kind_of(&node) else {
        panic!("expected facts");
    };
    assert_eq!(facts.facts.len(), 3);
    assert_eq!(facts.facts[0].0, "Name");
    assert_eq!(facts.facts[0].1, FactValue::Text("Ada".into()));
    assert_eq!(
        facts.facts[2].1,
        FactValue::Time {
            unix_seconds: 5,
            style: ui::TimeStyle::Date
        }
    );
}

#[test]
fn when_applies_the_closure_only_when_the_condition_holds() {
    let on: ui::Node<Never> = ui::text("a").when(true, |text| text.muted()).into();
    let off: ui::Node<Never> = ui::text("a").when(false, |text| text.muted()).into();
    let Kind::Text(on) = kind_of(&on) else {
        panic!("expected a text");
    };
    let Kind::Text(off) = kind_of(&off) else {
        panic!("expected a text");
    };
    assert_eq!(on.tone, Tone::Muted);
    assert_eq!(off.tone, Tone::Normal);

    let some: ui::Node<Never> = ui::text("a")
        .when_some(Some(2u32), |text, lines| text.max_lines(lines))
        .into();
    let none: ui::Node<Never> = ui::text("a")
        .when_some(None::<u32>, |text, lines| text.max_lines(lines))
        .into();
    let Kind::Text(some) = kind_of(&some) else {
        panic!("expected a text");
    };
    let Kind::Text(none) = kind_of(&none) else {
        panic!("expected a text");
    };
    assert_eq!(some.max_lines, Some(2));
    assert_eq!(none.max_lines, None);
}

#[test]
fn an_inline_carries_key_title_content_and_slots() {
    let inline = ui::inline("result", "4", ui::content::value("4", "2+2"))
        .primary("Copy to Clipboard", 1u8)
        .copy(2u8)
        .secondary("More", 3u8)
        .reveal(Action::labeled("Show", 4u8))
        .delete(5u8)
        .open_settings(6u8);
    assert_eq!(inline.key(), "result");
    assert_eq!(inline.title_text(), "4");
    assert_eq!(inline.actions().iter().count(), 6);
    assert_eq!(inline.actions().copy, Some(Action::new(2)));
    assert_eq!(
        inline.actions().iter().next().map(|(slot, _)| slot),
        Some(Slot::Primary)
    );

    let scored = inline.scored(1000);
    assert_eq!(scored.score, 1000);
    assert_eq!(scored.inline.key(), "result");
}

#[test]
fn a_bare_message_and_a_labeled_action_mix_on_one_inline() {
    let inline = ui::inline("k", "t", ui::text("x"))
        .copy(7u8)
        .copy(Action::labeled("Copy it", 8u8));
    assert_eq!(inline.actions().copy, Some(Action::labeled("Copy it", 8)));
}

#[test]
fn value_content_is_a_medium_gap_stack_of_display_and_caption() {
    let node = ui::content::value("4", "2+2");
    let Kind::Stack(stack) = kind_of(&node) else {
        panic!("expected a stack");
    };
    assert_eq!(stack.axis, Axis::Vertical);
    assert_eq!(stack.gap, Gap::Medium);
    let [display, caption] = stack.children.as_slice() else {
        panic!("expected two children");
    };
    let Kind::Text(display) = kind_of(display) else {
        panic!("expected text");
    };
    let Kind::Text(caption) = kind_of(caption) else {
        panic!("expected text");
    };
    assert_eq!(display.content, "4");
    assert_eq!(display.style, TextStyle::Display);
    assert_eq!(display.tone, Tone::Normal);
    assert_eq!(caption.content, "2+2");
    assert_eq!(caption.style, TextStyle::Caption);
    assert_eq!(caption.tone, Tone::Muted);
}

#[test]
fn error_content_reads_as_a_sentence_behind_a_danger_icon_with_its_caption_below_the_text() {
    let node = ui::content::error("Cannot divide by zero", "1/0");
    let Kind::Stack(row) = kind_of(&node) else {
        panic!("expected a stack");
    };
    assert_eq!(row.axis, Axis::Horizontal);
    // The icon stands at the message's first line, not between the
    // message and the caption.
    assert_eq!(row.align, Align::Start);
    let [icon, text] = row.children.as_slice() else {
        panic!("expected the icon and the text beside it");
    };
    let Kind::Icon(icon) = kind_of(icon) else {
        panic!("expected an icon");
    };
    assert_eq!(icon.icon, Icon::HeroIcon("exclamation-circle".into()));
    assert_eq!(icon.tone, Tone::Danger);
    assert_eq!(icon.size, IconSize::Small);
    let Kind::Stack(text) = kind_of(text) else {
        panic!("expected the message and the caption in one column");
    };
    assert_eq!(text.axis, Axis::Vertical);
    let [message, caption] = text.children.as_slice() else {
        panic!("expected the message and the caption");
    };
    let Kind::Text(message) = kind_of(message) else {
        panic!("expected text");
    };
    assert_eq!(message.content, "Cannot divide by zero");
    assert_eq!(message.style, TextStyle::Body);
    assert_eq!(message.tone, Tone::Normal);
    let Kind::Text(caption) = kind_of(caption) else {
        panic!("expected text");
    };
    assert_eq!(caption.content, "1/0");
    assert_eq!(caption.style, TextStyle::Caption);
    assert_eq!(caption.tone, Tone::Muted);
}

#[test]
fn value_content_is_84_points_and_error_content_64() {
    use crate::ui::layout;
    assert_eq!(layout::frame_height(&ui::content::value("4", "2+2")), 84.0);
    // A body line, a small gap and a caption, inside the frame's padding.
    assert_eq!(layout::frame_height(&ui::content::error("No", "1/0")), 64.0);
}

#[test]
fn the_frame_pads_short_content_to_the_minimum_and_clamps_tall_content() {
    use crate::ui::layout;
    let short: model::Content = ui::text("x").caption().into();
    assert_eq!(layout::frame_height(&short), layout::INLINE_MIN_HEIGHT);

    let tall: model::Content = ui::vstack()
        .children((0..20).map(|n| ui::text(format!("line {n}"))))
        .into();
    assert_eq!(layout::frame_height(&tall), layout::INLINE_MAX_HEIGHT);
}

#[test]
fn estimate_follows_the_layout_rules_per_kind() {
    use crate::ui::layout::{self, HOST};
    let leaf = |node: model::Content| layout::estimate_height(&node, &HOST);
    assert_eq!(leaf(ui::text("a").display().into()), 36.0);
    assert_eq!(leaf(ui::text("a").title().into()), 24.0);
    assert_eq!(leaf(ui::text("a").body().into()), 20.0);
    assert_eq!(leaf(ui::text("a").mono().into()), 20.0);
    assert_eq!(leaf(ui::text("a").caption().into()), 16.0);
    assert_eq!(leaf(ui::text("a").max_lines(3).into()), 60.0);
    assert_eq!(leaf(ui::icon(Icon::Emoji("x".into())).into()), 20.0);
    assert_eq!(leaf(ui::icon(Icon::Emoji("x".into())).small().into()), 16.0);
    assert_eq!(leaf(ui::badge("b").into()), 20.0);
    assert_eq!(
        leaf(ui::facts((0..3).map(|_| ("a", FactValue::from("b")))).into()),
        60.0
    );
    assert_eq!(leaf(ui::progress("p").into()), 24.0);
    assert_eq!(leaf(ui::divider().into()), 1.0);
    assert_eq!(leaf(ui::spacer().into()), 0.0);
    assert_eq!(leaf(ui::time(0).into()), 20.0);

    let column: model::Content = ui::vstack()
        .gap(Gap::Medium)
        .child(ui::text("a"))
        .child(ui::text("b"))
        .into();
    assert_eq!(leaf(column), 48.0);
    let row: model::Content = ui::hstack()
        .child(ui::text("a").display())
        .child(ui::text("b").caption())
        .into();
    assert_eq!(leaf(row), 36.0);
}

#[test]
fn a_response_holds_an_inline_next_to_its_rows() {
    let inline = ui::inline("k", "4", ui::content::value("4", "2+2")).scored(900);
    let only_inline = QueryResponse::<u8>::nothing().with_inline(inline.clone());
    assert!(!only_inline.is_nothing(), "an inline is a contribution");
    assert!(only_inline.results.is_none());
    assert_eq!(only_inline.inline, Some(inline));

    assert!(QueryResponse::<u8>::nothing().inline.is_none());
    assert!(QueryResponse::<u8>::results(Vec::new()).inline.is_none());
    let built = QueryResponse::<u8>::inline(ui::inline("k", "t", ui::text("x")).scored(1));
    assert!(built.results.is_none());
    assert_eq!(built.inline.map(|scored| scored.score), Some(1));
}
