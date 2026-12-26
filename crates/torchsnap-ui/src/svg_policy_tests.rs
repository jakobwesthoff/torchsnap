// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn svg(body: &str) -> String {
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16">{body}</svg>"#)
}

/// The document `text` rebuilt, or the reason it is refused.
fn run(text: &str) -> Result<String, Refusal> {
    let document = Document::parse(text).expect("the fixture is XML");
    sanitize(&document)
}

fn refusal(body: &str) -> Option<Refusal> {
    run(&svg(body)).err()
}

const RECT: &str = r##"<rect width="16" height="16"/>"##;

fn gradient(id: &str, stops: usize, href: Option<&str>) -> String {
    let href = href.map_or(String::new(), |target| format!(r##" href="#{target}""##));
    format!(
        r##"<linearGradient id="{id}"{href}>{}</linearGradient>"##,
        r##"<stop offset="0"/>"##.repeat(stops)
    )
}

// ---------------------------------------------------------
// Elements
// ---------------------------------------------------------

#[test]
fn every_element_outside_the_list_is_refused_by_name() {
    for name in [
        "use",
        "symbol",
        "mask",
        "clipPath",
        "pattern",
        "filter",
        "marker",
        "image",
        "text",
        "tspan",
        "textPath",
        "foreignObject",
        "switch",
        "style",
        "a",
        "animate",
        "set",
        "script",
        "view",
        "unknown",
    ] {
        assert_eq!(
            refusal(&format!("<{name}/>{RECT}")),
            Some(Refusal::Element(name.to_owned())),
            "{name}"
        );
    }
}

#[test]
fn an_svg_element_below_the_root_is_refused() {
    assert_eq!(refusal("<svg/>"), Some(Refusal::Element("svg".to_owned())));
}

#[test]
fn a_root_that_is_no_svg_element_is_refused() {
    for text in [
        r#"<svg width="16"/>"#,
        r#"<html xmlns="http://www.w3.org/2000/svg"/>"#,
        r#"<svg xmlns="urn:other"/>"#,
    ] {
        assert_eq!(run(text), Err(Refusal::NotSvg), "{text}");
    }
}

#[test]
fn title_desc_metadata_and_foreign_elements_are_left_out_with_their_content() {
    let body = format!(
        r##"<title>a</title><desc>b</desc><metadata><rdf:RDF xmlns:rdf="urn:rdf"/><use/></metadata><x:view xmlns:x="urn:x"><mask/></x:view><g xmlns=""><use/></g>{RECT}"##
    );
    let clean = run(&svg(&body)).expect("allowed");
    assert_eq!(
        clean,
        r#"<svg xmlns="http://www.w3.org/2000/svg" height="16" viewBox="0 0 16 16" width="16"><rect height="16" width="16"></rect></svg>"#
    );
}

// ---------------------------------------------------------
// Attributes
// ---------------------------------------------------------

#[test]
fn every_attribute_that_changes_the_picture_and_is_not_listed_is_refused() {
    for name in [
        "mask",
        "clip-path",
        "filter",
        "mix-blend-mode",
        "isolation",
        "paint-order",
        "vector-effect",
        "systemLanguage",
        "requiredFeatures",
        "transform-origin",
        // resvg scales a dash pattern by it, which can multiply the dashes.
        "pathLength",
    ] {
        assert_eq!(
            refusal(&format!(r#"<rect {name}="x"/>"#)),
            Some(Refusal::Attribute(name.to_owned())),
            "{name}"
        );
    }
}

#[test]
fn dash_and_marker_properties_pass_only_as_none() {
    for name in [
        "stroke-dasharray",
        "stroke-dashoffset",
        "marker",
        "marker-start",
        "marker-mid",
        "marker-end",
    ] {
        assert_eq!(
            refusal(&format!(r#"<rect {name}="none"/>"#)),
            None,
            "{name}"
        );
        assert_eq!(
            refusal(&format!(r#"<rect {name}="2 2"/>"#)),
            Some(Refusal::Attribute(name.to_owned())),
            "{name}"
        );
    }
}

#[test]
fn inert_attributes_are_dropped() {
    let clean = run(&svg(
        r##"<rect class="a" role="img" focusable="false" aria-label="x" data-name="y" clip-rule="evenodd" enable-background="new" overflow="visible" font-family="x" text-anchor="y" xml:space="preserve" width="1"/>"##,
    ))
    .expect("allowed");
    assert!(clean.contains(r#"<rect width="1"></rect>"#), "{clean}");
}

#[test]
fn attributes_in_a_namespace_are_dropped_except_xlink_href() {
    let text = r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:s="http://www.w3.org/2000/svg" xmlns:x="urn:x" xmlns:xlink="http://www.w3.org/1999/xlink" width="1" height="1"><linearGradient id="g" xlink:href="#h"><stop x:fill="red" s:fill="red"/></linearGradient><linearGradient id="h"><stop/></linearGradient></svg>"##;
    let clean = run(text).expect("allowed");
    assert!(clean.contains(r##"href="#h""##), "{clean}");
    assert!(!clean.contains("fill"), "{clean}");
}

#[test]
fn both_href_forms_on_one_gradient_are_refused() {
    let text = r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="1" height="1"><linearGradient id="g" href="#h" xlink:href="#h"/><linearGradient id="h"/></svg>"##;
    assert_eq!(run(text), Err(Refusal::Attribute("href".to_owned())));
}

#[test]
fn an_href_on_anything_but_a_gradient_is_refused() {
    assert_eq!(
        refusal(r##"<path href="#g"/>"##),
        Some(Refusal::Attribute("href".to_owned()))
    );
}

#[test]
fn an_id_is_written_for_gradients_only() {
    let clean = run(&svg(&format!(
        r##"<g id="a"/>{}<rect id="b" fill="url(#g)"/>"##,
        gradient("g", 1, None)
    )))
    .expect("allowed");
    assert!(!clean.contains(r#"id="a""#) && !clean.contains(r#"id="b""#));
    assert!(clean.contains(r#"id="g""#));
}

/// The value of the `display` attribute of the first `rect` of `clean`.
fn display_of(clean: &str) -> String {
    Document::parse(clean)
        .expect("the output is XML")
        .descendants()
        .find(|node| node.has_tag_name("rect"))
        .and_then(|rect| rect.attribute("display").map(str::to_owned))
        .expect("the rect keeps its display")
}

#[test]
fn a_value_is_escaped_where_it_is_written_and_reads_back_unchanged() {
    let from_attribute = run(&svg(
        r#"<rect display="a&#13;b&#9;c&#10;d &quot;&amp;&lt;e"/>"#,
    ))
    .expect("allowed");
    assert_eq!(display_of(&from_attribute), "a\rb\tc\nd \"&<e");
    // simplecss reads a value up to the first character it takes for
    // markup (a quote, `&`, `;`), so the style test keeps to controls.
    let from_style = run(&svg(r#"<rect style="display:a&#13;b&#9;c&#10;d"/>"#)).expect("allowed");
    assert_eq!(display_of(&from_style), "a\rb\tc\nd");
}

// ---------------------------------------------------------
// Style attribute
// ---------------------------------------------------------

#[test]
fn a_style_attribute_becomes_attributes() {
    let clean = run(&svg(
        r##"<rect style="fill:#fff; stroke:red;stroke-dasharray:none;-inkscape-stroke:none;font-size:3px" fill="#000" width="1"/>"##,
    ))
    .expect("allowed");
    assert!(
        clean.contains(r##"<rect fill="#fff" stroke="red" width="1"></rect>"##),
        "{clean}"
    );
    assert!(!clean.contains("style"), "{clean}");
}

#[test]
fn a_style_property_outside_the_list_is_refused() {
    for name in ["mask", "clip-path", "filter", "d", "transform", "href"] {
        assert_eq!(
            refusal(&format!(r#"<rect style="{name}:x"/>"#)),
            Some(Refusal::Style(name.to_owned())),
            "{name}"
        );
    }
}

#[test]
fn a_declaration_after_one_that_cannot_be_read_is_not_converted() {
    let clean = run(&svg(
        r##"<rect style="fill:red; 1x; stroke:url(#a)" width="1"/>"##,
    ))
    .expect("allowed");
    assert!(clean.contains(r#"fill="red""#), "{clean}");
    assert!(
        !clean.contains("stroke") && !clean.contains("url"),
        "{clean}"
    );
}

#[test]
fn a_style_url_follows_the_rules_of_an_attribute() {
    let with = |paint: &str| {
        refusal(&format!(
            r##"{}<rect style="fill:{paint}"/>"##,
            gradient("g", 1, None)
        ))
    };
    assert_eq!(with("url(#g)"), None);
    assert_eq!(
        with("url('#g')"),
        Some(Refusal::Attribute("fill".to_owned()))
    );
}

// ---------------------------------------------------------
// References
// ---------------------------------------------------------

#[test]
fn a_paint_names_a_gradient_in_the_strict_grammar_only() {
    let with = |paint: &str, name: &str| {
        refusal(&format!(
            r##"{}<rect {name}="{}"/>"##,
            gradient("g", 1, None),
            paint.replace('"', "&quot;")
        ))
    };
    for name in ["fill", "stroke"] {
        assert_eq!(with("url(#g)", name), None, "{name}");
        assert_eq!(with(" url(#g) ", name), None, "{name}");
        assert_eq!(with("red", name), None, "{name}");
        for bad in [
            "url('#g')",
            "url(\"#g\")",
            "url( #g )",
            "url(#g) red",
            "URL(#g)",
            "url(#g)x",
            "url(#g",
            "red url(#g)",
            "url(g)",
            "url(#)",
            "url(#g)url(#g)",
        ] {
            assert_eq!(
                with(bad, name),
                Some(Refusal::Attribute(name.to_owned())),
                "{name} {bad}"
            );
        }
    }
}

#[test]
fn a_paint_naming_no_gradient_is_refused() {
    assert_eq!(
        refusal(r##"<rect id="r" fill="url(#r)"/>"##),
        Some(Refusal::Reference("an id that names no gradient"))
    );
    assert_eq!(
        refusal(r##"<rect fill="url(#missing)"/>"##),
        Some(Refusal::Reference("an id that names no gradient"))
    );
}

#[test]
fn a_url_in_any_other_attribute_is_refused() {
    assert_eq!(
        refusal(r##"<rect stop-color="url(#g)"/>"##),
        Some(Refusal::Attribute("stop-color".to_owned()))
    );
}

#[test]
fn a_gradient_in_a_left_out_subtree_does_not_exist() {
    for wrapper in [
        ("<metadata>", "</metadata>"),
        ("<title>", "</title>"),
        (r#"<x:g xmlns:x="urn:x">"#, "</x:g>"),
        (r#"<g xmlns="">"#, "</g>"),
    ] {
        let body = format!(
            r##"{}{}{}<rect fill="url(#g)"/>"##,
            wrapper.0,
            gradient("g", 1, None),
            wrapper.1
        );
        assert_eq!(
            refusal(&body),
            Some(Refusal::Reference("an id that names no gradient")),
            "{}",
            wrapper.0
        );
    }
}

#[test]
fn a_gradient_id_may_not_repeat() {
    let body = format!("{}{}", gradient("g", 1, None), gradient("g", 1, None));
    assert_eq!(refusal(&body), Some(Refusal::DuplicateId));
}

#[test]
fn an_href_is_exactly_a_hash_and_an_id() {
    for href in [" #h", "#h ", "# h", "h", "#", "url(#h)"] {
        let body = format!(
            r##"<linearGradient id="g" href="{href}"/>{}"##,
            gradient("h", 1, None)
        );
        assert_eq!(
            refusal(&body),
            Some(Refusal::Reference("an href outside the grammar")),
            "{href:?}"
        );
    }
}

/// `links` links between `links + 1` gradients, all of one stop.
fn chain(links: usize) -> String {
    let mut body = String::new();
    for index in 0..=links {
        let next = (index < links).then(|| format!("g{}", index + 1));
        body.push_str(&gradient(&format!("g{index}"), 1, next.as_deref()));
    }
    body.push_str(r##"<rect fill="url(#g0)"/>"##);
    body
}

#[test]
fn a_gradient_chain_has_at_most_8_links() {
    assert_eq!(refusal(&chain(8)), None, "9 gradients, 8 links");
    assert_eq!(
        refusal(&chain(9)),
        Some(Refusal::Reference("an href chain that is too long")),
        "10 gradients, 9 links"
    );
}

#[test]
fn a_gradient_chain_may_not_loop() {
    let body = format!(
        "{}{}{}",
        gradient("a", 1, Some("b")),
        gradient("b", 1, Some("a")),
        r##"<rect fill="url(#a)"/>"##
    );
    assert_eq!(
        refusal(&body),
        Some(Refusal::Reference("an href chain that loops"))
    );
}

// ---------------------------------------------------------
// Caps, at their edges
// ---------------------------------------------------------

fn bare(body: &str) -> String {
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100">{body}</svg>"#)
}

#[test]
fn the_svg_element_and_4999_others_are_the_most() {
    assert!(run(&bare(&"<g/>".repeat(4_999))).is_ok());
    assert_eq!(
        run(&bare(&"<g/>".repeat(5_000))),
        Err(Refusal::TooManyElements)
    );
}

#[test]
fn a_left_out_subtree_costs_no_element() {
    assert!(
        run(&bare(&format!(
            "<metadata>{}</metadata>",
            "<g/>".repeat(6_000)
        )))
        .is_ok()
    );
}

#[test]
fn the_attribute_values_may_hold_a_mebibyte() {
    let padded = |bytes: usize| bare(&format!(r#"<g transform="{}"/>"#, " ".repeat(bytes)));
    // The rebuilt root carries a view box of 11 bytes and a width and a
    // height of 3 each.
    assert!(run(&padded(1024 * 1024 - 17)).is_ok());
    assert_eq!(
        run(&padded(1024 * 1024 - 16)),
        Err(Refusal::TooLarge {
            limit: MAX_ATTRIBUTE_BYTES
        })
    );
}

#[test]
fn the_svg_element_and_63_groups_are_the_deepest() {
    let nested = |groups: usize| {
        bare(&format!(
            "{}{}",
            "<g>".repeat(groups),
            "</g>".repeat(groups)
        ))
    };
    assert!(run(&nested(63)).is_ok(), "64 levels");
    assert_eq!(run(&nested(64)), Err(Refusal::TooDeep), "65 levels");
}

#[test]
fn at_most_64_stops_resolve_for_a_gradient() {
    assert_eq!(refusal(&gradient("g", 64, None)), None);
    assert_eq!(
        refusal(&gradient("g", 65, None)),
        Some(Refusal::TooManyStops)
    );
    let chained = format!(
        "{}{}",
        gradient("a", 32, Some("b")),
        gradient("b", 33, None)
    );
    assert_eq!(refusal(&chained), Some(Refusal::TooManyStops));
    let chained = format!(
        "{}{}",
        gradient("a", 32, Some("b")),
        gradient("b", 32, None)
    );
    assert_eq!(refusal(&chained), None);
}

#[test]
fn shapes_times_two_times_the_stops_may_come_to_65536() {
    let shapes = |count: usize| {
        format!(
            "{}{}",
            gradient("g", 64, None),
            r##"<rect fill="url(#g)"/>"##.repeat(count)
        )
    };
    assert_eq!(refusal(&shapes(512)), None);
    assert_eq!(refusal(&shapes(513)), Some(Refusal::PaintCost));
    // Shapes in defs count, and a gradient nobody uses counts.
    let hidden = format!(
        "{}<defs>{}</defs>",
        gradient("g", 64, None),
        "<rect/>".repeat(513)
    );
    assert_eq!(refusal(&hidden), Some(Refusal::PaintCost));
}

#[test]
fn at_most_256_elements_have_an_opacity() {
    let faded =
        |count: usize, value: &str| refusal(&format!(r#"<g opacity="{value}"/>"#).repeat(count));
    assert_eq!(faded(256, "0.5"), None);
    assert_eq!(faded(257, "0.5"), Some(Refusal::TooMuchOpacity));
    assert_eq!(faded(300, "1"), None, "an opacity of 1 costs nothing");
    assert_eq!(
        faded(257, "1.0"),
        Some(Refusal::TooMuchOpacity),
        "counted as written"
    );
}

#[test]
fn at_most_8_opacities_nest() {
    let nested = |depth: usize| {
        refusal(&format!(
            "{}{}",
            r#"<g opacity="0.9">"#.repeat(depth),
            "</g>".repeat(depth)
        ))
    };
    assert_eq!(nested(8), None);
    assert_eq!(nested(9), Some(Refusal::TooMuchOpacity));
}

#[test]
fn path_tokens_are_counted_generously() {
    assert_eq!(geometry_tokens("M0 0L1 1", true), Some(6));
    assert_eq!(geometry_tokens("M0,0 L1,1z", true), Some(7));
    assert_eq!(geometry_tokens("1-2", false), Some(2));
    assert_eq!(geometry_tokens("1.5.5", false), Some(2));
    assert_eq!(geometry_tokens("1e-5 2E+3", false), Some(2));
    assert_eq!(geometry_tokens("a.5.5.5 00.5.5", true), Some(6));
    assert_eq!(geometry_tokens("M0 0X", true), None);
    assert_eq!(geometry_tokens("L1 1", false), None);
    assert_eq!(geometry_tokens("e1", true), None);
}

#[test]
fn at_most_16384_geometry_tokens_in_all() {
    let path = |tokens: usize| refusal(&format!(r#"<path d="M{}"/>"#, " 0".repeat(tokens - 1)));
    assert_eq!(path(16_384), None);
    assert_eq!(path(16_385), Some(Refusal::TooManyGeometryTokens));
    let split = format!(
        r#"<path d="M{}"/><polygon points="{}"/>"#,
        " 0".repeat(8_191),
        "0 ".repeat(8_193)
    );
    assert_eq!(refusal(&split), Some(Refusal::TooManyGeometryTokens));
    assert_eq!(
        refusal(r#"<path d="M0 0 X"/>"#),
        Some(Refusal::Attribute("d".to_owned()))
    );
    assert_eq!(
        refusal(r#"<polygon points="1 1 L"/>"#),
        Some(Refusal::Attribute("points".to_owned()))
    );
}

#[test]
fn a_bounded_document_deeper_than_the_stack_allows_is_still_refused_not_overflowed() {
    let nested = bare(&format!("{}{}", "<g>".repeat(1000), "</g>".repeat(1000)));
    assert_eq!(run(&nested), Err(Refusal::TooDeep));
}

// ---------------------------------------------------------
// Numbers
// ---------------------------------------------------------

fn numbers(value: &str, units: bool) -> Vec<(f64, String)> {
    let mut found = Vec::new();
    assert!(for_each_number(value, units, |number, unit| {
        found.push((number, unit.to_owned()));
        true
    }));
    found
}

#[test]
fn numbers_are_read_as_svg_writes_them() {
    let plain = |values: &[f64]| {
        values
            .iter()
            .map(|v| (*v, String::new()))
            .collect::<Vec<_>>()
    };
    assert_eq!(numbers("1 2,3", false), plain(&[1.0, 2.0, 3.0]));
    assert_eq!(numbers("-.5+2.-3", false), plain(&[-0.5, 2.0, -3.0]));
    assert_eq!(numbers("1.5.5", false), plain(&[1.5, 0.5]));
    assert_eq!(
        numbers("1e3 2E-1 1e+2", false),
        plain(&[1000.0, 0.2, 100.0])
    );
    assert_eq!(numbers("M1,2l3 4z", false), plain(&[1.0, 2.0, 3.0, 4.0]));
    assert_eq!(numbers("a.5.5.5 00.5.5", false).len(), 5);
    assert_eq!(
        numbers("1e", false),
        plain(&[1.0]),
        "an exponent needs digits"
    );
    assert_eq!(
        numbers("translate(10) 2em 3% 4px 5", true),
        vec![
            (10.0, String::new()),
            (2.0, "em".to_owned()),
            (3.0, "%".to_owned()),
            (4.0, "px".to_owned()),
            (5.0, String::new()),
        ]
    );
    assert_eq!(numbers("1em", true), vec![(1.0, "em".to_owned())]);
    assert_eq!(numbers("1e3em", true), vec![(1000.0, "em".to_owned())]);
}

fn sized(view_box: &str, body: &str) -> String {
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{view_box}">{body}</svg>"#)
}

fn number_refusal(name: &str) -> Option<Refusal> {
    Some(Refusal::Number(name.to_owned()))
}

#[test]
fn a_value_may_reach_the_device_bound_and_not_more() {
    // 500000 pixels at 512 pixels for 64 units: 62500 units.
    let circle =
        |radius: &str| run(&sized("0 0 64 64", &format!(r#"<circle r="{radius}"/>"#))).err();
    assert_eq!(circle("62500"), None);
    assert_eq!(circle("62501"), number_refusal("r"));
    assert_eq!(circle("-62501"), number_refusal("r"));
    assert_eq!(circle("1e70"), number_refusal("r"));
    assert_eq!(circle("3e38"), number_refusal("r"));
    // The user bound caps a large view box.
    let huge = |radius: &str| {
        run(&sized(
            "0 0 4096 4096",
            &format!(r#"<circle r="{radius}"/>"#),
        ))
        .err()
    };
    assert_eq!(huge("100000"), None);
    assert_eq!(huge("100001"), number_refusal("r"));
}

#[test]
fn the_arc_that_asks_kurbo_for_billions_of_cubics_is_refused() {
    let arc = sized("0 0 24 24", r#"<path d="M0 0A1 1 0 0 1 1e70 0"/>"#);
    assert_eq!(run(&arc).err(), number_refusal("d"));
}

#[test]
fn units_count_in_user_units() {
    let radius =
        |radius: &str| run(&sized("0 0 64 64", &format!(r#"<circle r="{radius}"/>"#))).err();
    assert_eq!(radius("5000em"), None, "60000 units");
    assert_eq!(radius("5209em"), number_refusal("r"), "62508 units");
}

#[test]
fn a_length_with_a_unit_that_is_not_known_is_refused() {
    let radius =
        |radius: &str| run(&sized("0 0 64 64", &format!(r#"<circle r="{radius}"/>"#))).err();
    assert_eq!(radius("1furlong"), number_refusal("r"));
    assert_eq!(
        radius("1 px"),
        None,
        "a space ends the number, px is no number"
    );
    assert_eq!(radius("1in"), None);
    assert_eq!(radius("700in"), number_refusal("r"));
    assert_eq!(radius("1e9%"), number_refusal("r"));
    assert_eq!(radius("100%"), None);
}

#[test]
fn the_numbers_of_a_path_add_up_because_commands_are_relative() {
    let triangle = |side: &str| {
        run(&sized(
            "0 0 64 64",
            &format!(r#"<path d="M0 0 l{side} 0 l0 {side} z"/>"#),
        ))
        .err()
    };
    assert_eq!(triangle("31250"), None, "62500 in all");
    assert_eq!(triangle("31251"), number_refusal("d"));
    let points = run(&sized(
        "0 0 64 64",
        r#"<polygon points="0,0 40000,0 40000,40000"/>"#,
    ));
    assert_eq!(points.err(), number_refusal("points"));
}

#[test]
fn the_view_sets_the_bound() {
    // 0.5 units are 256 pixels: 500000 pixels reach 976 of them.
    let radius = |view_box: &str, radius: &str| {
        run(&sized(view_box, &format!(r#"<circle r="{radius}"/>"#))).err()
    };
    assert_eq!(radius("0 0 1 1", "976"), None);
    assert_eq!(radius("0 0 1 1", "977"), number_refusal("r"));
    // The smaller side counts.
    assert_eq!(radius("0 0 900 1", "976"), None);
    assert_eq!(radius("0 0 900 1", "977"), number_refusal("r"));
}

fn root_of(attributes: &str) -> Result<RootBox, Refusal> {
    let text = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" {attributes}/>"#);
    root_box(Document::parse(&text).expect("XML").root_element())
}

fn measured(attributes: &str) -> (f64, f64, f64, f64) {
    let found = root_of(attributes).expect("a box");
    (found.min_x, found.min_y, found.width, found.height)
}

#[test]
fn the_box_comes_from_a_view_box_of_four_plain_numbers() {
    assert_eq!(measured(r#"viewBox="0 0 24 48""#), (0.0, 0.0, 24.0, 48.0));
    assert_eq!(
        measured(r#"viewBox="1,2,3,4" width="9" height="9""#),
        (1.0, 2.0, 3.0, 4.0)
    );
    assert_eq!(
        measured(r#"viewBox=" -1 , 2.5 3e1 +4 ""#),
        (-1.0, 2.5, 30.0, 4.0)
    );
}

#[test]
fn without_a_view_box_the_box_comes_from_a_plain_width_and_height() {
    assert_eq!(
        measured(r#"width="32" height="16px""#),
        (0.0, 0.0, 32.0, 16.0)
    );
    assert_eq!(
        measured(r#"width=" 32px " height="1e1""#),
        (0.0, 0.0, 32.0, 10.0)
    );
}

#[test]
fn a_root_the_box_cannot_be_read_from_is_refused() {
    for (attributes, name) in [
        (r#"viewBox="0 0 24""#, "viewBox"),
        (r#"viewBox="0 0 0 24""#, "viewBox"),
        (r#"viewBox="0 0 -1 1""#, "viewBox"),
        (r#"viewBox="0 0 24 24 24""#, "viewBox"),
        (r#"viewBox="0 0 1e999 1""#, "viewBox"),
        (r#"viewBox="0 0 x 64 64""#, "viewBox"),
        (r#"viewBox="0 0 64px 64""#, "viewBox"),
        (r#"viewBox="0 0 1e-40 1e-40""#, "viewBox"),
        (r#"viewBox="0 0 24 9e-7""#, "viewBox"),
        (r#"width="1e-40" height="1""#, "viewBox"),
        (r#"width="0" height="1""#, "viewBox"),
        (r#"width="1in" height="2in""#, "width"),
        (r#"width="50%" height="50%""#, "width"),
        (r#"width="0.001%" height="0.001%""#, "width"),
        (r#"width="32""#, "height"),
        (r#"width="1e-30""#, "height"),
        (r#"width="px" height="1""#, "width"),
        ("", "width"),
    ] {
        assert_eq!(
            root_of(attributes).err(),
            Some(Refusal::Attribute(name.to_owned())),
            "{attributes}"
        );
    }
}

#[test]
fn the_rebuilt_root_states_the_box_and_nothing_else_about_the_scale() {
    let clean = run(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="2 3 24 48" width="1e-30" height="9" preserveAspectRatio="xMidYMid slice"/>"#,
    )
    .expect("allowed");
    assert_eq!(
        clean,
        r#"<svg xmlns="http://www.w3.org/2000/svg" height="48" viewBox="2 3 24 48" width="24"></svg>"#
    );
    let clean = run(r#"<svg xmlns="http://www.w3.org/2000/svg" width="16px" height="8"/>"#)
        .expect("allowed");
    assert_eq!(
        clean,
        r#"<svg xmlns="http://www.w3.org/2000/svg" height="8" viewBox="0 0 16 8" width="16"></svg>"#
    );
}

#[test]
fn the_largest_scale_is_the_one_the_bound_assumes() {
    // 5e5 pixels over 512 pixels per unit of the smaller side.
    let circle = |view_box: &str, radius: &str| {
        run(&sized(view_box, &format!(r#"<circle r="{radius}"/>"#))).err()
    };
    assert_eq!(circle("0 0 900 1", "976"), None);
    assert_eq!(circle("0 0 900 1", "977"), number_refusal("r"));
    assert_eq!(circle("0 0 1 900", "977"), number_refusal("r"));
}

// ---------------------------------------------------------
// Inheritance
// ---------------------------------------------------------

#[test]
fn a_stroke_width_inherited_from_a_group_is_bounded_where_it_is_used() {
    let nested = |outer: &str, scale: &str| {
        run(&sized(
            "0 0 64 64",
            &format!(
                r##"<g stroke-width="{outer}"><g transform="scale({scale})"><path d="M0 0L1 1" stroke="#000"/></g></g>"##
            ),
        ))
        .err()
    };
    assert_eq!(nested("62500", "1"), None);
    assert_eq!(nested("62500", "1000"), number_refusal("stroke-width"));
    assert_eq!(nested("62", "1000"), None, "62 < 62.5");
    assert_eq!(nested("63", "1000"), number_refusal("stroke-width"));
}

#[test]
fn a_stroke_width_is_inherited_through_the_chain_until_something_sets_another() {
    let svg = sized(
        "0 0 64 64",
        r##"<g stroke-width="62500"><g transform="scale(1000)"><g stroke-width="1"><path d="M0 0L1 1"/></g></g></g>"##,
    );
    assert_eq!(run(&svg).err(), None, "the inner group sets 1");
    let inherit = sized(
        "0 0 64 64",
        r##"<g stroke-width="62500"><g transform="scale(1000)"><path stroke-width="inherit" d="M0 0L1 1"/></g></g>"##,
    );
    assert_eq!(run(&inherit).err(), number_refusal("stroke-width"));
}

#[test]
fn a_stroke_width_in_a_unit_counts_in_user_units() {
    let width = |value: &str| {
        run(&sized(
            "0 0 64 64",
            &format!(r#"<path d="M0 0L1 1" stroke-width="{value}"/>"#),
        ))
        .err()
    };
    assert_eq!(width("5000em"), None);
    assert_eq!(width("5209em"), number_refusal("stroke-width"));
}

#[test]
fn a_percentage_stroke_width_is_a_share_of_the_view() {
    let width = |value: &str| {
        run(&sized(
            "0 0 64 64",
            &format!(r#"<path d="M0 0L1 1" stroke-width="{value}"/>"#),
        ))
        .err()
    };
    assert_eq!(width("50%"), None);
    assert_eq!(width("1e9%"), number_refusal("stroke-width"));
    let inherited = run(&sized(
        "0 0 64 64",
        r#"<g stroke-width="1e5%"><g transform="scale(1000)"><path d="M0 0L1 1"/></g></g>"#,
    ));
    assert_eq!(inherited.err(), number_refusal("stroke-width"));
}

#[test]
fn a_stroke_width_from_a_style_is_bounded_as_an_attribute_is() {
    let own = run(&sized(
        "0 0 64 64",
        r#"<g transform="scale(1000)"><path d="M0 0L1 1" style="stroke-width:62500"/></g>"#,
    ));
    assert_eq!(own.err(), number_refusal("stroke-width"));
    let inherited = run(&sized(
        "0 0 64 64",
        r#"<g style="stroke-width:62500"><g transform="scale(1000)"><path d="M0 0L1 1"/></g></g>"#,
    ));
    assert_eq!(inherited.err(), number_refusal("stroke-width"));
}

#[test]
fn a_stroke_width_that_is_no_length_is_one_as_in_usvg() {
    let garbage = run(&sized(
        "0 0 64 64",
        r#"<g stroke-width="62500"><g transform="scale(1000)"><path d="M0 0L1 1" stroke-width="wide"/></g></g>"#,
    ));
    assert_eq!(garbage.err(), None, "usvg strokes 1 wide, not 62500");
}

#[test]
fn the_miterlimit_is_a_ratio_of_at_most_10() {
    let miter = |value: &str| {
        run(&sized(
            "0 0 64 64",
            &format!(r#"<g stroke-miterlimit="{value}"/>"#),
        ))
        .err()
    };
    assert_eq!(miter("4"), None);
    assert_eq!(miter("10"), None);
    assert_eq!(miter("10.01"), number_refusal("stroke-miterlimit"));
    assert_eq!(miter("1e4"), number_refusal("stroke-miterlimit"));
    assert_eq!(miter("-11"), number_refusal("stroke-miterlimit"));
}

#[test]
fn a_rotation_about_a_point_shifts_by_twice_its_centre() {
    let rotated = |centre: u32| {
        run(&sized(
            "0 0 64 64",
            &format!(
                r#"<g transform="rotate(45 {centre} {centre})"><circle r="{}"/></g>"#,
                // What the shift leaves of the bound of 62500.
                62_500 - 4 * centre
            ),
        ))
        .err()
    };
    assert_eq!(rotated(15_000), None);
    assert_eq!(
        run(&sized(
            "0 0 64 64",
            r#"<g transform="rotate(45 15000 15000)"><circle r="2501"/></g>"#
        ))
        .err(),
        number_refusal("r")
    );
}

#[test]
fn a_transform_may_translate_scale_rotate_and_matrix() {
    let transform = |value: &str| {
        run(&sized(
            "0 0 64 64",
            &format!(r#"<rect transform="{value}"/>"#),
        ))
        .err()
    };
    for value in [
        "translate(1)",
        "translate(1 2)",
        "translate(1,2) scale(2)",
        "scale(2 3)",
        "rotate(45)",
        "rotate(45 8 8)",
        "matrix(1 0 0 1 5 5)",
        "  translate( 1 ,2 ) ,scale(2)  ",
        "",
    ] {
        assert_eq!(transform(value), None, "{value:?}");
    }
    for value in [
        "skewX(30)",
        "skewY(30)",
        "translate()",
        "translate(1 2 3)",
        "scale(1 2 3)",
        "rotate(1 2)",
        "matrix(1 2 3)",
        "translate(1",
        "translate 1",
        "foo(1)",
        "translate(1)x",
        "translate(1furlong)",
    ] {
        assert_eq!(transform(value), number_refusal("transform"), "{value:?}");
    }
    assert_eq!(transform("translate(62501)"), number_refusal("transform"));
    assert_eq!(
        transform("matrix(1 0 0 1 0 1e9)"),
        number_refusal("transform")
    );
}

#[test]
fn scales_and_shifts_add_up_along_a_chain() {
    let nested = |transform: &str, depth: usize| {
        run(&sized(
            "0 0 64 64",
            &format!(
                r#"{}<circle r="1"/>{}"#,
                format!(r#"<g transform="{transform}">"#).repeat(depth),
                "</g>".repeat(depth)
            ),
        ))
        .err()
    };
    // Each translation is in the space the ones above made.
    assert_eq!(nested("translate(30000)", 2), None);
    assert_eq!(nested("translate(30000)", 3), number_refusal("transform"));
    assert_eq!(nested("scale(10)", 3), None, "1000");
    assert_eq!(
        nested("scale(10)", 5),
        number_refusal("transform"),
        "the bound is gone"
    );
    // A shrinking scale does not make room.
    assert_eq!(nested("scale(0.001)", 62), None);
}

#[test]
fn a_value_in_a_scaled_space_has_a_lower_bound() {
    let circle = |radius: &str| {
        run(&sized(
            "0 0 64 64",
            &format!(r#"<g transform="scale(10)"><circle r="{radius}"/></g>"#),
        ))
        .err()
    };
    assert_eq!(circle("6250"), None);
    assert_eq!(circle("6251"), number_refusal("r"));
}

#[test]
fn the_stroke_width_the_gradient_geometry_and_the_view_box_are_bounded_too() {
    for (attribute, element) in [
        ("stroke-width", "rect"),
        ("stroke-miterlimit", "rect"),
        ("x", "rect"),
        ("width", "rect"),
        ("cx", "ellipse"),
        ("rx", "ellipse"),
        ("x2", "line"),
        ("fx", "radialGradient"),
        ("fr", "radialGradient"),
        ("offset", "stop"),
        ("viewBox", "rect"),
    ] {
        let body = format!(r#"<{element} {attribute}="1e9"/>"#);
        assert_eq!(
            run(&sized("0 0 64 64", &body)).err(),
            number_refusal(attribute),
            "{attribute}"
        );
    }
}
