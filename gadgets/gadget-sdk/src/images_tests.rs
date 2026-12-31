// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::io::Read;

use serde::{Deserialize, Serialize};

use super::*;
use crate::testing::{self, Fakes, PendingRequest, RequestKind};
use crate::{Cmd, Gadget, GadgetEvent, StartContext, StartError};

const PICTURE: &[u8] = b"a picture";

/// The size and content of the new picture, or why there is none.
type Outcome = Result<(u32, u32, Vec<u8>), String>;

#[derive(Debug, Clone, Serialize, Deserialize)]
enum Msg {
    Info,
    Transform(u8),
    Transformed(Outcome),
}

#[derive(Default)]
struct Converter {
    info: Option<Result<ImageInfo, ImageError>>,
    transformed: Option<Outcome>,
}

crate::wire_gadget!(ConverterWiring for Converter);

impl Gadget for Converter {
    type Msg = Msg;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        Ok((Self::default(), Cmd::none()))
    }

    fn update(&mut self, event: GadgetEvent<Msg>) -> Cmd<Msg> {
        match event {
            GadgetEvent::Msg(Msg::Info) => {
                self.info = Some(info(&Blob::from_bytes(PICTURE)));
                Cmd::none()
            }
            GadgetEvent::Msg(Msg::Transform(quality)) => Cmd::task("transform", async move {
                let picture = Blob::from_bytes(PICTURE);
                let within = ImageSize {
                    width: 40,
                    height: 30,
                };
                let result =
                    transform(&picture, OutputFormat::WebpLossy(quality), Some(within)).await;
                Msg::Transformed(result.map_err(|error| error.to_string()).map(|new| {
                    let mut bytes = Vec::new();
                    new.content
                        .reader()
                        .read_to_end(&mut bytes)
                        .expect("the content can be read");
                    (new.size.width, new.size.height, bytes)
                }))
            }),
            GadgetEvent::Msg(Msg::Transformed(result)) => {
                self.transformed = Some(result);
                Cmd::none()
            }
            _ => Cmd::none(),
        }
    }
}

/// The gadget after `msg`, with what `arrange` set in the fakes before it.
/// A start of a gadget begins with fresh fakes.
fn started_with(msg: Msg, arrange: impl FnOnce(&Fakes)) -> testing::TestGadget<Converter> {
    let mut gadget = testing::start::<Converter>().expect("starts");
    arrange(&Fakes::current());
    drop(testing::update(&mut gadget, GadgetEvent::Msg(msg)));
    gadget
}

fn started(msg: Msg) -> testing::TestGadget<Converter> {
    started_with(msg, |_| {})
}

fn info_of_picture(arrange: impl FnOnce(&Fakes)) -> Option<Result<ImageInfo, ImageError>> {
    let mut gadget = started_with(Msg::Info, arrange);
    testing::with_gadget(&mut gadget, |converter| converter.info.clone())
}

#[test]
fn info_is_what_the_test_set_for_these_bytes() {
    assert_eq!(
        info_of_picture(|_| {}),
        Some(Err(ImageError::UnsupportedFormat))
    );

    let described = ImageInfo::new(
        ImageFormat::Jpeg,
        ImageSize {
            width: 4,
            height: 3,
        },
        true,
        8,
        false,
    );
    for answer in [
        Ok(described),
        Err(ImageError::TooLarge),
        Err(ImageError::Other("damaged".to_owned())),
    ] {
        let set = info_of_picture(|fakes| fakes.set_image_info(PICTURE, answer.clone()));
        assert_eq!(set, Some(answer));
    }
}

fn answered(outcome: Result<TransformedImage, ImageError>) -> Option<Outcome> {
    let mut gadget = started(Msg::Transform(85));
    drop(testing::answer_transform(
        &mut gadget,
        "webp-lossy",
        outcome,
    ));
    testing::with_gadget(&mut gadget, |converter| converter.transformed.clone())
}

#[test]
fn an_awaited_transformation_gives_the_new_picture() {
    let new = TransformedImage::new(
        Blob::from_bytes(b"smaller"),
        ImageSize {
            width: 40,
            height: 30,
        },
    );

    assert_eq!(answered(Ok(new)), Some(Ok((40, 30, b"smaller".to_vec()))));
}

#[test]
fn a_failed_transformation_says_why() {
    for (error, text) in [
        (
            ImageError::UnsupportedFormat,
            "the format of the picture is not supported",
        ),
        (ImageError::TooLarge, "the picture is too large"),
        (ImageError::Other("damaged".to_owned()), "damaged"),
    ] {
        let Some(Err(why)) = answered(Err(error)) else {
            panic!("expected the error");
        };
        assert!(why.contains(text), "{why}");
    }
}

#[test]
fn a_transformation_the_host_refuses_to_start_is_rejected() {
    let mut gadget = started(Msg::Transform(0));

    assert_eq!(testing::pending(), Vec::<PendingRequest>::new());
    let transformed = testing::with_gadget(&mut gadget, |converter| converter.transformed.clone());
    let Some(Err(why)) = transformed else {
        panic!("expected the refusal");
    };
    assert!(why.contains("the quality must be 1 to 100"), "{why}");
}

#[test]
fn a_pending_transformation_is_named_by_its_output() {
    let _gadget = started(Msg::Transform(85));

    let pending: Vec<(RequestKind, String)> = testing::pending()
        .into_iter()
        .map(|request| (request.kind, request.target))
        .collect();

    assert_eq!(pending, [(RequestKind::Transform, "webp-lossy".to_owned())]);
}

#[test]
fn a_test_can_refuse_the_next_start() {
    let mut gadget = started_with(Msg::Transform(85), |fakes| {
        let full = StartError::Busy("full".to_owned());
        fakes.refuse_next_start(RequestKind::Transform, full);
    });

    let transformed = testing::with_gadget(&mut gadget, |converter| converter.transformed.clone());
    let Some(Err(why)) = transformed else {
        panic!("expected the refusal");
    };
    assert!(why.contains("full"), "{why}");
}
