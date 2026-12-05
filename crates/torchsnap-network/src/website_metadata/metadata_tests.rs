// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

// =========================================================
// Title and description extraction
// =========================================================

#[test]
fn extracts_og_title_over_html_title() {
    let html = r#"
            <html><head>
                <title>HTML Title</title>
                <meta property="og:title" content="OG Title" />
            </head><body></body></html>
        "#;
    let base = Url::parse("https://example.com").expect("valid URL");
    let meta = extract_metadata(html, &base);
    assert_eq!(meta.title.as_deref(), Some("OG Title"));
}

#[test]
fn falls_back_to_html_title() {
    let html = r#"
            <html><head>
                <title>HTML Title</title>
            </head><body></body></html>
        "#;
    let base = Url::parse("https://example.com").expect("valid URL");
    let meta = extract_metadata(html, &base);
    assert_eq!(meta.title.as_deref(), Some("HTML Title"));
}

#[test]
fn extracts_og_description_over_meta_description() {
    let html = r#"
            <html><head>
                <meta name="description" content="Meta Desc" />
                <meta property="og:description" content="OG Desc" />
            </head><body></body></html>
        "#;
    let base = Url::parse("https://example.com").expect("valid URL");
    let meta = extract_metadata(html, &base);
    assert_eq!(meta.description.as_deref(), Some("OG Desc"));
}

#[test]
fn handles_empty_meta_content_gracefully() {
    let html = r#"
            <html><head>
                <meta property="og:title" content="" />
                <title>Fallback</title>
            </head><body></body></html>
        "#;
    let base = Url::parse("https://example.com").expect("valid URL");
    let meta = extract_metadata(html, &base);
    assert_eq!(meta.title.as_deref(), Some("Fallback"));
}

#[test]
fn no_title_or_description_returns_none() {
    let html = "<html><head></head><body></body></html>";
    let base = Url::parse("https://example.com").expect("valid URL");
    let meta = extract_metadata(html, &base);
    assert!(meta.title.is_none());
    assert!(meta.description.is_none());
}

// =========================================================
// SVG detection
// =========================================================

#[test]
fn is_likely_svg_detects_svg_tag() {
    assert!(is_likely_svg(
        b"<svg xmlns='http://www.w3.org/2000/svg'></svg>"
    ));
    assert!(is_likely_svg(
        b"<?xml version='1.0'?><svg viewBox='0 0 100 100'></svg>"
    ));
}

#[test]
fn is_likely_svg_rejects_non_svg() {
    assert!(!is_likely_svg(&[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A
    ]));
    assert!(!is_likely_svg(b""));
    assert!(!is_likely_svg(b"<html><body>hello</body></html>"));
}

#[test]
fn is_likely_svg_respects_4kb_window() {
    let mut early_svg = b"<svg></svg>".to_vec();
    early_svg.resize(8192, b' ');
    assert!(is_likely_svg(&early_svg));

    let mut late_svg = vec![b' '; 4100];
    late_svg.extend_from_slice(b"<svg></svg>");
    assert!(!is_likely_svg(&late_svg));
}

// =========================================================
// parse_favicon_rel
// =========================================================

#[test]
fn parse_rel_icon() {
    assert_eq!(parse_favicon_rel("icon"), Some(FaviconRel::Icon));
}

#[test]
fn parse_rel_shortcut_icon() {
    assert_eq!(parse_favicon_rel("shortcut icon"), Some(FaviconRel::Icon));
}

#[test]
fn parse_rel_apple_touch_icon() {
    assert_eq!(
        parse_favicon_rel("apple-touch-icon"),
        Some(FaviconRel::AppleTouchIcon)
    );
}

#[test]
fn parse_rel_case_insensitive() {
    assert_eq!(parse_favicon_rel("Icon"), Some(FaviconRel::Icon));
    assert_eq!(parse_favicon_rel("ICON"), Some(FaviconRel::Icon));
    assert_eq!(
        parse_favicon_rel("Apple-Touch-Icon"),
        Some(FaviconRel::AppleTouchIcon)
    );
}

#[test]
fn parse_rel_non_favicon_returns_none() {
    assert_eq!(parse_favicon_rel("stylesheet"), None);
    assert_eq!(parse_favicon_rel("preload"), None);
    assert_eq!(parse_favicon_rel(""), None);
}

// =========================================================
// detect_favicon_format
// =========================================================

#[test]
fn format_from_type_attr() {
    assert_eq!(
        detect_favicon_format(Some("image/svg+xml"), "/icon.png"),
        FaviconFormat::Svg
    );
    assert_eq!(
        detect_favicon_format(Some("image/png"), "/icon.svg"),
        FaviconFormat::Png
    );
    assert_eq!(
        detect_favicon_format(Some("image/x-icon"), "/icon.png"),
        FaviconFormat::Ico
    );
    assert_eq!(
        detect_favicon_format(Some("image/vnd.microsoft.icon"), "/icon.png"),
        FaviconFormat::Ico
    );
    assert_eq!(
        detect_favicon_format(Some("image/webp"), "/icon.png"),
        FaviconFormat::Other
    );
}

#[test]
fn format_from_extension_fallback() {
    assert_eq!(
        detect_favicon_format(None, "https://example.com/icon.svg"),
        FaviconFormat::Svg
    );
    assert_eq!(
        detect_favicon_format(None, "https://example.com/icon.png"),
        FaviconFormat::Png
    );
    assert_eq!(
        detect_favicon_format(None, "https://example.com/favicon.ico"),
        FaviconFormat::Ico
    );
    assert_eq!(
        detect_favicon_format(None, "https://example.com/icon.webp"),
        FaviconFormat::Other
    );
    assert_eq!(
        detect_favicon_format(None, "https://example.com/icon"),
        FaviconFormat::Other
    );
}

#[test]
fn format_extension_ignores_query_and_fragment() {
    assert_eq!(
        detect_favicon_format(None, "https://example.com/icon.svg?v=2"),
        FaviconFormat::Svg
    );
    assert_eq!(
        detect_favicon_format(None, "https://example.com/icon.png#hash"),
        FaviconFormat::Png
    );
}

// =========================================================
// parse_favicon_sizes
// =========================================================

#[test]
fn sizes_single_value() {
    assert_eq!(
        parse_favicon_sizes(Some("192x192")),
        Some(FaviconSize::Pixels {
            width: 192,
            height: 192
        })
    );
}

#[test]
fn sizes_multi_value_picks_largest() {
    assert_eq!(
        parse_favicon_sizes(Some("16x16 32x32 192x192")),
        Some(FaviconSize::Pixels {
            width: 192,
            height: 192
        })
    );
}

#[test]
fn sizes_any_keyword() {
    assert_eq!(parse_favicon_sizes(Some("any")), Some(FaviconSize::Any));
    assert_eq!(parse_favicon_sizes(Some("ANY")), Some(FaviconSize::Any));
}

#[test]
fn sizes_empty_or_none() {
    assert_eq!(parse_favicon_sizes(None), None);
    assert_eq!(parse_favicon_sizes(Some("")), None);
    assert_eq!(parse_favicon_sizes(Some("   ")), None);
}

#[test]
fn sizes_garbage_ignored() {
    assert_eq!(parse_favicon_sizes(Some("notasize")), None);
    assert_eq!(parse_favicon_sizes(Some("abc x def")), None);
}

// =========================================================
// Scoring
// =========================================================

fn make_candidate(
    format: FaviconFormat,
    rel: FaviconRel,
    best_size: Option<FaviconSize>,
) -> FaviconCandidate {
    FaviconCandidate {
        url: "https://example.com/icon".to_string(),
        rel,
        format,
        best_size,
    }
}

#[test]
fn svg_beats_any_raster() {
    let svg = make_candidate(FaviconFormat::Svg, FaviconRel::Icon, None);
    let large_png = make_candidate(
        FaviconFormat::Png,
        FaviconRel::Icon,
        Some(FaviconSize::Pixels {
            width: 512,
            height: 512,
        }),
    );
    assert!(score_favicon(&svg) > score_favicon(&large_png));
}

#[test]
fn larger_png_beats_smaller_png() {
    let large = make_candidate(
        FaviconFormat::Png,
        FaviconRel::Icon,
        Some(FaviconSize::Pixels {
            width: 192,
            height: 192,
        }),
    );
    let small = make_candidate(
        FaviconFormat::Png,
        FaviconRel::Icon,
        Some(FaviconSize::Pixels {
            width: 32,
            height: 32,
        }),
    );
    assert!(score_favicon(&large) > score_favicon(&small));
}

#[test]
fn png_192_beats_apple_touch_icon_implied_180() {
    let png_192 = make_candidate(
        FaviconFormat::Png,
        FaviconRel::Icon,
        Some(FaviconSize::Pixels {
            width: 192,
            height: 192,
        }),
    );
    let apple = make_candidate(FaviconFormat::Png, FaviconRel::AppleTouchIcon, None);
    assert!(score_favicon(&png_192) > score_favicon(&apple));
}

#[test]
fn apple_touch_icon_beats_unsized_generic_icon() {
    let apple = make_candidate(FaviconFormat::Png, FaviconRel::AppleTouchIcon, None);
    let unsized_icon = make_candidate(FaviconFormat::Png, FaviconRel::Icon, None);
    assert!(score_favicon(&apple) > score_favicon(&unsized_icon));
}

#[test]
fn ico_loses_to_png_at_same_size() {
    let png = make_candidate(
        FaviconFormat::Png,
        FaviconRel::Icon,
        Some(FaviconSize::Pixels {
            width: 32,
            height: 32,
        }),
    );
    let ico = make_candidate(
        FaviconFormat::Ico,
        FaviconRel::Icon,
        Some(FaviconSize::Pixels {
            width: 32,
            height: 32,
        }),
    );
    assert!(score_favicon(&png) > score_favicon(&ico));
}

// =========================================================
// End-to-end favicon extraction
// =========================================================

#[test]
fn svg_wins_over_apple_touch_icon_and_png() {
    let html = r#"
            <html><head>
                <link rel="apple-touch-icon" href="/apple-icon.png" />
                <link rel="icon" type="image/png" sizes="192x192" href="/icon-192.png" />
                <link rel="icon" type="image/svg+xml" href="/icon.svg" />
            </head><body></body></html>
        "#;
    let base = Url::parse("https://example.com").expect("valid URL");
    let meta = extract_metadata(html, &base);
    assert_eq!(
        meta.favicon_url.as_deref(),
        Some("https://example.com/icon.svg")
    );
}

#[test]
fn large_png_wins_over_small_png() {
    let html = r#"
            <html><head>
                <link rel="icon" type="image/png" sizes="16x16" href="/icon-16.png" />
                <link rel="icon" type="image/png" sizes="192x192" href="/icon-192.png" />
            </head><body></body></html>
        "#;
    let base = Url::parse("https://example.com").expect("valid URL");
    let meta = extract_metadata(html, &base);
    assert_eq!(
        meta.favicon_url.as_deref(),
        Some("https://example.com/icon-192.png")
    );
}

#[test]
fn apple_touch_icon_without_sizes_loses_to_png_192() {
    let html = r#"
            <html><head>
                <link rel="apple-touch-icon" href="/apple-icon.png" />
                <link rel="icon" type="image/png" sizes="192x192" href="/icon-192.png" />
            </head><body></body></html>
        "#;
    let base = Url::parse("https://example.com").expect("valid URL");
    let meta = extract_metadata(html, &base);
    assert_eq!(
        meta.favicon_url.as_deref(),
        Some("https://example.com/icon-192.png")
    );
}

#[test]
fn apple_touch_icon_beats_unsized_generic_icon_e2e() {
    let html = r#"
            <html><head>
                <link rel="icon" href="/favicon.ico" />
                <link rel="apple-touch-icon" href="/apple-icon.png" />
            </head><body></body></html>
        "#;
    let base = Url::parse("https://example.com").expect("valid URL");
    let meta = extract_metadata(html, &base);
    assert_eq!(
        meta.favicon_url.as_deref(),
        Some("https://example.com/apple-icon.png")
    );
}

#[test]
fn resolves_relative_favicon_url() {
    let html = r#"
            <html><head>
                <link rel="icon" href="assets/favicon.ico" />
            </head><body></body></html>
        "#;
    let base = Url::parse("https://example.com/page/").expect("valid URL");
    let meta = extract_metadata(html, &base);
    assert_eq!(
        meta.favicon_url.as_deref(),
        Some("https://example.com/page/assets/favicon.ico")
    );
}

#[test]
fn falls_back_to_default_favicon_ico() {
    let html = "<html><head></head><body></body></html>";
    let base = Url::parse("https://example.com/some/path").expect("valid URL");
    let meta = extract_metadata(html, &base);
    assert_eq!(
        meta.favicon_url.as_deref(),
        Some("https://example.com/favicon.ico")
    );
}

#[test]
fn shortcut_icon_is_discovered() {
    let html = r#"
            <html><head>
                <link rel="shortcut icon" href="/old-favicon.ico" />
            </head><body></body></html>
        "#;
    let base = Url::parse("https://example.com").expect("valid URL");
    let meta = extract_metadata(html, &base);
    assert_eq!(
        meta.favicon_url.as_deref(),
        Some("https://example.com/old-favicon.ico")
    );
}

#[test]
fn mixed_formats_with_sizes() {
    let html = r#"
            <html><head>
                <link rel="icon" type="image/x-icon" href="/favicon.ico" />
                <link rel="icon" type="image/png" sizes="32x32" href="/icon-32.png" />
                <link rel="icon" type="image/png" sizes="16x16" href="/icon-16.png" />
                <link rel="apple-touch-icon" sizes="180x180" href="/apple-180.png" />
            </head><body></body></html>
        "#;
    let base = Url::parse("https://example.com").expect("valid URL");
    let meta = extract_metadata(html, &base);
    // apple-touch-icon 180×180 has area 32400, which beats PNG 32×32 (1024)
    assert_eq!(
        meta.favicon_url.as_deref(),
        Some("https://example.com/apple-180.png")
    );
}

// =========================================================
// decode_data_uri
// =========================================================

#[test]
fn decode_data_uri_base64_png() {
    use base64::Engine;
    let png_bytes = b"\x89PNG\r\n\x1a\n fake png data";
    let b64 = base64::engine::general_purpose::STANDARD.encode(png_bytes);
    let uri = format!("data:image/png;base64,{b64}");

    let (mime, bytes) = decode_data_uri(&uri).expect("decodes successfully");
    assert_eq!(mime, "image/png");
    assert_eq!(bytes, png_bytes);
}

#[test]
fn decode_data_uri_base64_ico() {
    use base64::Engine;
    let ico_bytes = b"\x00\x00\x01\x00 fake ico";
    let b64 = base64::engine::general_purpose::STANDARD.encode(ico_bytes);
    let uri = format!("data:image/x-icon;base64,{b64}");

    let (mime, bytes) = decode_data_uri(&uri).expect("decodes successfully");
    assert_eq!(mime, "image/x-icon");
    assert_eq!(bytes, ico_bytes);
}

#[test]
fn decode_data_uri_percent_encoded_svg() {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"></svg>"#;
    let encoded =
        percent_encoding::utf8_percent_encode(svg, percent_encoding::NON_ALPHANUMERIC).to_string();
    let uri = format!("data:image/svg+xml,{encoded}");

    let (mime, bytes) = decode_data_uri(&uri).expect("decodes successfully");
    assert_eq!(mime, "image/svg+xml");
    assert_eq!(bytes, svg.as_bytes());
}

#[test]
fn decode_data_uri_plain_svg_no_encoding() {
    let svg = "<svg xmlns='http://www.w3.org/2000/svg'></svg>";
    let uri = format!("data:image/svg+xml,{svg}");

    let (mime, bytes) = decode_data_uri(&uri).expect("decodes successfully");
    assert_eq!(mime, "image/svg+xml");
    assert_eq!(bytes, svg.as_bytes());
}

#[test]
fn decode_data_uri_base64_with_whitespace() {
    use base64::Engine;
    let data = b"some image data that is long enough to matter";
    let b64 = base64::engine::general_purpose::STANDARD.encode(data);
    let b64_with_newline = format!("  {b64}  ");
    let uri = format!("data:image/webp;base64,{b64_with_newline}");

    let (mime, bytes) = decode_data_uri(&uri).expect("decodes despite whitespace");
    assert_eq!(mime, "image/webp");
    assert_eq!(bytes, data);
}

#[test]
fn decode_data_uri_strips_mime_parameters() {
    use base64::Engine;
    let data = b"<svg></svg>";
    let b64 = base64::engine::general_purpose::STANDARD.encode(data);
    let uri = format!("data:image/svg+xml;charset=utf-8;base64,{b64}");

    let (mime, bytes) = decode_data_uri(&uri).expect("decodes successfully");
    assert_eq!(mime, "image/svg+xml");
    assert_eq!(bytes, data);
}

#[test]
fn decode_data_uri_normalizes_mime_to_lowercase() {
    use base64::Engine;
    let data = b"fake png";
    let b64 = base64::engine::general_purpose::STANDARD.encode(data);
    let uri = format!("data:Image/PNG;base64,{b64}");

    let (mime, _) = decode_data_uri(&uri).expect("decodes successfully");
    assert_eq!(mime, "image/png");
}

#[test]
fn decode_data_uri_non_image_type_returns_none() {
    let uri = "data:text/plain,hello world";
    assert!(decode_data_uri(uri).is_none());
}

#[test]
fn decode_data_uri_application_type_returns_none() {
    use base64::Engine;
    let data = b"some data";
    let b64 = base64::engine::general_purpose::STANDARD.encode(data);
    let uri = format!("data:application/octet-stream;base64,{b64}");
    assert!(decode_data_uri(&uri).is_none());
}

#[test]
fn decode_data_uri_no_comma_returns_none() {
    assert!(decode_data_uri("data:image/png;base64").is_none());
}

#[test]
fn decode_data_uri_not_a_data_uri_returns_none() {
    assert!(decode_data_uri("https://example.com/favicon.png").is_none());
    assert!(decode_data_uri("").is_none());
}

#[test]
fn decode_data_uri_invalid_base64_returns_none() {
    let uri = "data:image/png;base64,!!not-valid-base64!!";
    assert!(decode_data_uri(uri).is_none());
}

#[test]
fn decode_data_uri_empty_payload_is_valid() {
    let uri = "data:image/png;base64,";
    let (mime, bytes) = decode_data_uri(uri).expect("empty payload is valid");
    assert_eq!(mime, "image/png");
    assert!(bytes.is_empty());
}

#[test]
fn extract_metadata_data_uri_favicon_passes_through() {
    let svg = "<svg xmlns='http://www.w3.org/2000/svg'></svg>";
    let encoded =
        percent_encoding::utf8_percent_encode(svg, percent_encoding::NON_ALPHANUMERIC).to_string();
    let data_uri = format!("data:image/svg+xml,{encoded}");
    let html = format!(
        r#"<html><head><link rel="icon" type="image/svg+xml" href="{data_uri}"/></head></html>"#
    );

    let base = Url::parse("https://example.com").expect("valid URL");
    let meta = extract_metadata(&html, &base);

    // The raw data: URI must be preserved as favicon_url.
    assert_eq!(meta.favicon_url.as_deref(), Some(data_uri.as_str()));
}

#[test]
fn page_metadata_is_complete_when_all_fields_present() {
    let meta = PageMetadata {
        title: Some("Title".to_string()),
        description: Some("Desc".to_string()),
        favicon_url: Some("https://example.com/icon.png".to_string()),
    };
    assert!(meta.is_complete());
}

#[test]
fn page_metadata_is_not_complete_with_missing_fields() {
    let meta = PageMetadata {
        title: Some("Title".to_string()),
        description: None,
        favicon_url: Some("https://example.com/icon.png".to_string()),
    };
    assert!(!meta.is_complete());
}
