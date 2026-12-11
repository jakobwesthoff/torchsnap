// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::{Arc, Mutex};

use super::*;

const SQUARE_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect width="16" height="16" fill="#3584e4"/></svg>"##;

/// A PNG's width and height, from its header.
fn png_size(png: &[u8]) -> (u32, u32) {
    assert_eq!(&png[1..4], b"PNG", "a PNG");
    let number = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().expect("four bytes"));
    (number(16), number(20))
}

struct Fixture {
    dir: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().expect("a temp dir"),
        }
    }

    fn file(&self, name: &str, contents: &[u8]) -> PathBuf {
        let path = self.dir.path().join(name);
        std::fs::write(&path, contents).expect("write the file");
        path
    }

    /// A desktop file whose `Icon=` is `icon`.
    fn desktop_file(&self, icon: &str) -> PathBuf {
        self.file(
            "app.desktop",
            format!("[Desktop Entry]\nType=Application\nName=App\nIcon={icon}\n").as_bytes(),
        )
    }
}

/// The names, themes and sizes a lookup was asked for.
type Asked = Arc<Mutex<Vec<(String, String, u32)>>>;

/// Icons whose lookup finds every name as `found` and records what it
/// was asked for.
fn icons_finding(found: Option<PathBuf>, theme: Watched<String>) -> (XdgIcons, Asked) {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&asked);
    let icons = XdgIcons {
        theme,
        lookup: Box::new(move |name, theme, size| {
            recorded
                .lock()
                .expect("not poisoned")
                .push((name.to_owned(), theme.to_owned(), size));
            found.clone()
        }),
    };
    (icons, asked)
}

fn hicolor() -> Watched<String> {
    Watched::new("hicolor".to_owned()).0
}

#[test]
fn an_absolute_icon_path_is_used_as_it_is() {
    let fixture = Fixture::new();
    let IconImage::Png(png) = draw_svg(SQUARE_SVG.as_bytes(), 16).expect("drawn") else {
        panic!("an SVG is drawn as PNG");
    };
    let icon = fixture.file("icon.png", &png);
    let (icons, asked) = icons_finding(None, hicolor());

    let image = icons
        .file_icon(&fixture.desktop_file(icon.to_str().expect("utf-8")), 256)
        .expect("the icon is read");

    assert_eq!(image, IconImage::Png(png));
    assert!(asked.lock().expect("not poisoned").is_empty());
}

#[test]
fn a_named_icon_is_looked_up_in_the_current_theme() {
    let fixture = Fixture::new();
    let svg = fixture.file("org.gnome.Calculator.svg", SQUARE_SVG.as_bytes());
    let (theme, setter) = Watched::new("hicolor".to_owned());
    let (icons, asked) = icons_finding(Some(svg), theme);
    let desktop_file = fixture.desktop_file("org.gnome.Calculator");

    icons.file_icon(&desktop_file, 256).expect("found");
    setter.deliver("Adwaita".to_owned());
    icons.file_icon(&desktop_file, 256).expect("found");

    assert_eq!(
        *asked.lock().expect("not poisoned"),
        [
            ("org.gnome.Calculator".to_owned(), "hicolor".to_owned(), 256),
            ("org.gnome.Calculator".to_owned(), "Adwaita".to_owned(), 256),
        ]
    );
    assert_eq!(icons.icon_theme().as_deref(), Some("Adwaita"));
}

#[test]
fn an_svg_icon_is_drawn_as_png_of_the_asked_size() {
    let fixture = Fixture::new();
    let svg = fixture.file("org.gnome.Calculator.svg", SQUARE_SVG.as_bytes());
    let (icons, _) = icons_finding(Some(svg), hicolor());

    let image = icons
        .file_icon(&fixture.desktop_file("org.gnome.Calculator"), 128)
        .expect("drawn");

    let IconImage::Png(png) = image else {
        panic!("a coloured SVG is drawn: {image:?}");
    };
    assert_eq!(png_size(&png), (128, 128));
}

#[test]
fn a_symbolic_svg_is_a_template_icon_and_not_drawn() {
    let fixture = Fixture::new();
    let svg = fixture.file(
        "org.gnome.Settings-display-symbolic.svg",
        SQUARE_SVG.as_bytes(),
    );
    let (icons, _) = icons_finding(Some(svg.clone()), hicolor());

    let image = icons
        .file_icon(
            &fixture.desktop_file("org.gnome.Settings-display-symbolic"),
            256,
        )
        .expect("found");

    assert_eq!(image, IconImage::TemplateIcon(svg));
}

#[test]
fn a_desktop_file_without_an_icon_has_none() {
    let fixture = Fixture::new();
    let desktop_file = fixture.file(
        "app.desktop",
        b"[Desktop Entry]\nType=Application\nName=App\n",
    );
    let (icons, _) = icons_finding(None, hicolor());

    let error = icons.file_icon(&desktop_file, 256).expect_err("no icon");

    let text = format!("{:#}", anyhow::Error::new(error));
    assert!(text.ends_with("names no icon"), "{text}");
}

#[test]
fn an_icon_the_theme_lacks_is_an_error() {
    let fixture = Fixture::new();
    let (icons, _) = icons_finding(None, hicolor());

    let error = icons
        .file_icon(&fixture.desktop_file("org.example.Missing"), 256)
        .expect_err("not found");

    let text = format!("{:#}", anyhow::Error::new(error));
    assert!(
        text.ends_with("find the icon org.example.Missing in the theme hicolor"),
        "{text}"
    );
}

#[test]
fn an_icon_in_another_format_is_an_error() {
    let fixture = Fixture::new();
    let xpm = fixture.file("old.xpm", b"/* XPM */");
    let (icons, _) = icons_finding(Some(xpm), hicolor());

    let error = icons
        .file_icon(&fixture.desktop_file("old"), 256)
        .expect_err("not drawn");

    let text = format!("{:#}", anyhow::Error::new(error));
    assert!(text.ends_with("is no SVG or PNG icon"), "{text}");
}
