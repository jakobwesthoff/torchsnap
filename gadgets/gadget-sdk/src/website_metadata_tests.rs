// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn favicon_or_returns_an_icon_of_the_model_crate() {
    let fakes = crate::testing::fakes();
    fakes.set_website(
        "example.com",
        Metadata::Found(CacheEntry::new(
            None,
            None,
            Some("torchsnap-favicon://localhost/e.png"),
        )),
    );
    let fallback = Icon::HeroIcon("globe-alt".into());

    assert_eq!(
        favicon_or("example.com", fallback.clone()),
        Icon::AssetIcon("torchsnap-favicon://localhost/e.png".into())
    );
    assert_eq!(favicon_or("unknown.example", fallback.clone()), fallback);
}

#[test]
fn a_favicon_reference_becomes_an_asset_icon() {
    let icon = icon_of(
        Some("torchsnap-favicon://localhost/a.png".into()),
        Icon::Emoji("x".into()),
    );
    assert!(matches!(icon, Icon::AssetIcon(ref r) if r == "torchsnap-favicon://localhost/a.png"));
}

#[test]
fn a_site_without_a_favicon_gets_the_fallback() {
    let icon = icon_of(None, Icon::Emoji("x".into()));
    assert!(matches!(icon, Icon::Emoji(ref e) if e == "x"));
}

#[test]
fn an_entry_for_a_test_is_built_from_its_three_texts() {
    let entry = CacheEntry::new(Some("T"), None, Some("torchsnap-favicon://x"));
    assert_eq!(entry.title.as_deref(), Some("T"));
    assert_eq!(entry.description, None);
    assert_eq!(entry.favicon.as_deref(), Some("torchsnap-favicon://x"));
    assert!(wit::CacheEntry::from(entry).props.is_empty());
}

#[test]
fn a_lookup_result_converts_both_ways_and_the_host_one_carries_no_props() {
    for metadata in [
        Metadata::Found(CacheEntry::new(Some("T"), None, None)),
        Metadata::NoData,
        Metadata::Unreachable,
        Metadata::Pending,
    ] {
        let host = wit::LookupResult::from(metadata.clone());
        if let wit::LookupResult::Hit(entry) = &host {
            assert!(entry.props.is_empty());
        }
        assert_eq!(Metadata::from(host), metadata);
    }
}

#[test]
fn every_case_of_the_host_error_arrives_as_its_own_and_goes_back() {
    let cases = [
        (
            wit::WebsiteMetadataError::InvalidDomain("a".into()),
            WebsiteMetadataError::InvalidDomain("a".into()),
        ),
        (
            wit::WebsiteMetadataError::Other("b".into()),
            WebsiteMetadataError::Other("b".into()),
        ),
    ];
    for (host, ours) in cases {
        assert_eq!(WebsiteMetadataError::from(host), ours.clone());
        assert_eq!(
            WebsiteMetadataError::from(wit::WebsiteMetadataError::from(ours.clone())),
            ours
        );
    }
}
