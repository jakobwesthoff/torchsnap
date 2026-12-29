// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::io::Cursor;
use std::path::PathBuf;

use torchsnap_base::error::{Chain, find_source};
use torchsnap_builtin_gadgets::ports::installed_apps::InstalledApps as CoreInstalledApps;
use torchsnap_platform::fake::Fake;
use torchsnap_platform::{DiscoveredApp, IconImage, PlatformError};

use super::*;

fn png(side: u32) -> IconImage {
    let image = image::RgbaImage::from_pixel(side, side, image::Rgba([1, 2, 3, 255]));
    let mut bytes = Cursor::new(Vec::new());
    image
        .write_to(&mut bytes, image::ImageFormat::Png)
        .expect("encode a PNG");
    IconImage::Png(bytes.into_inner())
}

/// The picture of an icon the adapter hands out.
fn picture(icon: SystemIcon) -> DynamicImage {
    match icon {
        SystemIcon::Picture(picture) => picture,
        SystemIcon::TemplateIcon(svg) => panic!("a template icon: {}", svg.display()),
    }
}

fn safari() -> DiscoveredApp {
    DiscoveredApp {
        id: "/Applications/Safari.app".to_owned(),
        name: "Safari".to_owned(),
        path: PathBuf::from("/Applications/Safari.app"),
        bundle_id: Some("com.apple.Safari".to_owned()),
        keywords: Vec::new(),
    }
}

fn apps_of(fake: &Fake) -> PlatformApps {
    let platform = fake.platform();
    PlatformApps::new(
        platform.app_discovery,
        platform.app_launcher,
        platform.icons,
    )
}

#[test]
fn an_app_is_known_by_the_id_the_platform_gives_it() {
    let fake = Fake::new();
    fake.state().apps = vec![DiscoveredApp {
        id: "org.gnome.Nautilus.desktop".to_owned(),
        name: "Files".to_owned(),
        path: PathBuf::from("/usr/share/applications/org.gnome.Nautilus.desktop"),
        bundle_id: None,
        keywords: Vec::new(),
    }];

    let apps = apps_of(&fake).discover().expect("the fake lists its apps");

    assert_eq!(apps[0].id, "org.gnome.Nautilus.desktop");
}

#[test]
fn an_app_is_known_by_its_bundle_path() {
    let fake = Fake::new();
    fake.state().apps = vec![safari()];

    let apps = apps_of(&fake).discover().expect("the fake lists its apps");

    assert_eq!(apps.len(), 1);
    assert_eq!(apps[0].id, "/Applications/Safari.app");
    assert_eq!(apps[0].name, "Safari");
    assert_eq!(apps[0].path, PathBuf::from("/Applications/Safari.app"));
    assert_eq!(apps[0].bundle_id.as_deref(), Some("com.apple.Safari"));
    assert_eq!(apps[0].icon, None);
}

#[test]
fn a_failed_app_listing_is_an_error() {
    let fake = Fake::new();
    fake.fail("AppDiscovery::applications");

    let error = apps_of(&fake)
        .discover()
        .err()
        .expect("the failure reaches the gadget");

    assert!(matches!(error, InstalledAppsError::Scan(_)), "{error}");
    assert_eq!(
        Chain(&error).to_string(),
        "list the installed applications: AppDiscovery::applications failed: set to fail by the test"
    );
    assert!(find_source::<PlatformError>(&error).is_some(), "{error}");
}

#[test]
fn an_app_icon_is_the_decoded_file_icon_at_the_cache_size() {
    let fake = Fake::new();
    fake.state().apps = vec![safari()];
    fake.state()
        .file_icons
        .insert(PathBuf::from("/Applications/Safari.app"), png(4));
    let apps = apps_of(&fake);
    let app = apps.discover().expect("listed").remove(0);

    let icon = picture(apps.icon(&app).expect("drawn").expect("an icon"));

    assert_eq!((icon.width(), icon.height()), (4, 4));
    assert!(
        fake.calls().contains(&format!(
            "Icons::file_icon /Applications/Safari.app {ICON_SIZE}"
        )),
        "{:?}",
        fake.calls()
    );
}

#[test]
fn a_template_icon_is_handed_on_as_its_svg_file() {
    let fake = Fake::new();
    fake.state().apps = vec![safari()];
    let svg = PathBuf::from("/usr/share/icons/Adwaita/symbolic/apps/safari-symbolic.svg");
    fake.state().file_icons.insert(
        PathBuf::from("/Applications/Safari.app"),
        IconImage::TemplateIcon(svg.clone()),
    );
    let apps = apps_of(&fake);
    let app = apps.discover().expect("listed").remove(0);

    let icon = apps.icon(&app).expect("found").expect("an icon");

    assert!(
        matches!(&icon, SystemIcon::TemplateIcon(file) if *file == svg),
        "{icon:?}"
    );
}

#[test]
fn a_template_icon_is_no_picture_where_a_picture_is_needed() {
    let fake = Fake::new();
    fake.state().file_icons.insert(
        PathBuf::from("/usr/share/applications/org.gnome.Terminal.desktop"),
        IconImage::TemplateIcon(PathBuf::from("/icons/terminal-symbolic.svg")),
    );

    let error = file_icon(
        fake.platform().icons.as_ref(),
        Path::new("/usr/share/applications/org.gnome.Terminal.desktop"),
    )
    .expect_err("no picture");

    assert_eq!(
        error.to_string(),
        "the icon of /usr/share/applications/org.gnome.Terminal.desktop is the template icon \
         /icons/terminal-symbolic.svg, which is no picture"
    );
}

#[test]
fn the_icon_theme_is_the_platforms() {
    let fake = Fake::new();
    assert_eq!(apps_of(&fake).icon_theme(), None);

    fake.state().icon_theme = Some("Adwaita".to_owned());

    assert_eq!(apps_of(&fake).icon_theme().as_deref(), Some("Adwaita"));
}

#[test]
fn an_icon_that_cannot_be_drawn_is_an_error() {
    let fake = Fake::new();
    fake.state().apps = vec![safari()];
    let apps = apps_of(&fake);
    let app = apps.discover().expect("listed").remove(0);

    let error = apps.icon(&app).expect_err("no icon was set");

    assert!(matches!(error, InstalledAppsError::Icon(_)), "{error}");
    assert!(
        Chain(&error)
            .to_string()
            .contains("/Applications/Safari.app"),
        "{}",
        Chain(&error)
    );
}

#[test]
fn an_app_launches_by_its_id_at_the_path_the_discovery_found() {
    let fake = Fake::new();
    fake.state().apps = vec![DiscoveredApp {
        id: "org.gnome.Calculator.desktop".to_owned(),
        name: "Calculator".to_owned(),
        path: PathBuf::from("/usr/share/applications/org.gnome.Calculator.desktop"),
        bundle_id: None,
        keywords: vec!["Taschenrechner".to_owned()],
    }];
    let apps = apps_of(&fake);
    let listed = apps.discover().expect("listed");
    assert_eq!(listed[0].keywords, ["Taschenrechner"]);

    apps.launch(
        "org.gnome.Calculator.desktop",
        &torchsnap_gadget_services::host_api::host::OpenLimit::none(),
    )
    .expect("launched");

    assert!(
        fake.calls().contains(
            &"AppLauncher::launch /usr/share/applications/org.gnome.Calculator.desktop".to_owned()
        ),
        "{:?}",
        fake.calls()
    );
}

#[test]
fn an_app_the_last_discovery_did_not_list_does_not_launch() {
    let fake = Fake::new();
    fake.state().apps = vec![safari()];
    let apps = apps_of(&fake);
    apps.discover().expect("listed");

    let error = apps
        .launch(
            "/Applications/Gone.app",
            &torchsnap_gadget_services::host_api::host::OpenLimit::none(),
        )
        .expect_err("not discovered");

    assert!(matches!(error, InstalledAppsError::Launch(_)), "{error}");
    assert_eq!(
        Chain(&error).to_string(),
        "launch an application: no app `/Applications/Gone.app` was discovered"
    );
    assert!(
        !fake
            .calls()
            .iter()
            .any(|call| call.starts_with("AppLauncher::launch")),
        "{:?}",
        fake.calls()
    );
}

#[test]
fn a_failed_launch_is_a_launch_error_with_the_platforms_cause() {
    let fake = Fake::new();
    fake.state().apps = vec![safari()];
    fake.fail("AppLauncher::launch");
    let apps = apps_of(&fake);
    apps.discover().expect("listed");

    let error = apps
        .launch(
            "/Applications/Safari.app",
            &torchsnap_gadget_services::host_api::host::OpenLimit::none(),
        )
        .expect_err("the platform fails");

    assert!(matches!(error, InstalledAppsError::Launch(_)), "{error}");
    assert!(find_source::<PlatformError>(&error).is_some(), "{error}");
}
