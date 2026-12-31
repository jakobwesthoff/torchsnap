// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Images host import
//
// `info` answers within the call, as it reads only what the
// file says. A transformation is a request on the pool of all
// pictures. Both work on a blob the gadget holds, so neither
// needs a permission.
// =========================================================

use std::sync::Arc;

use torchsnap_base::blob::MemoryBlob;
use torchsnap_base::console::Level;
use torchsnap_gadget_services::images::image_pool::{DecodeSource, ImagePool};
use torchsnap_gadget_services::images::info::{ReadStopped, info};
use torchsnap_gadget_services::images::transform_job::transform_on;
use torchsnap_gadget_ui::images::{
    ImageError as PictureError, ImageInfo as PictureInfo, ImageSize, JpegOptions,
    OutputFormat as PictureOutput, Rgb, check_transform,
};
use wasmtime::component::Resource;

use crate::bindings::torchsnap::host::image_types::ImageSize as WitSize;
use crate::bindings::torchsnap::host::images::{
    Host, ImageError, ImageInfo, OutputFormat, TransformedImage,
};
use crate::bindings::torchsnap::host::requests::{RequestId, StartError};

use super::super::GadgetState;
use super::super::requests::{Kind, Outcome, Stop, Work, request_thread};
use super::blobs::BlobEntry;

pub(super) const TARGET: &str = "gadget.cap.images";

impl From<WitSize> for ImageSize {
    fn from(size: WitSize) -> Self {
        Self {
            width: size.width,
            height: size.height,
        }
    }
}

impl From<ImageSize> for WitSize {
    fn from(size: ImageSize) -> Self {
        Self {
            width: size.width,
            height: size.height,
        }
    }
}

impl From<OutputFormat> for PictureOutput {
    fn from(output: OutputFormat) -> Self {
        match output {
            OutputFormat::Png => Self::Png,
            OutputFormat::Tiff => Self::Tiff,
            OutputFormat::WebpLossless => Self::WebpLossless,
            OutputFormat::WebpLossy(quality) => Self::WebpLossy(quality),
            OutputFormat::Jpeg(options) => Self::Jpeg(JpegOptions {
                quality: options.quality,
                background: Rgb {
                    red: options.background.red,
                    green: options.background.green,
                    blue: options.background.blue,
                },
            }),
        }
    }
}

impl From<PictureError> for ImageError {
    fn from(error: PictureError) -> Self {
        match error {
            PictureError::UnsupportedFormat => Self::UnsupportedFormat,
            PictureError::TooLarge => Self::TooLarge,
            PictureError::Other(why) => Self::Other(why),
        }
    }
}

impl From<PictureInfo> for ImageInfo {
    fn from(info: PictureInfo) -> Self {
        Self {
            format: info.format.into(),
            size: info.size.into(),
            has_alpha: info.has_alpha,
            bits_per_channel: info.bits_per_channel,
            animated: info.animated,
        }
    }
}

impl Host for GadgetState {
    fn info(
        &mut self,
        image: Resource<BlobEntry>,
    ) -> wasmtime::Result<Result<ImageInfo, ImageError>> {
        let blob = self.blob(&image)?;
        let described = info(blob.as_ref(), &|| self.call_bounds())
            // The call ran out of time or the gadget was turned off.
            .map_err(|ReadStopped| wasmtime::Trap::Interrupt)?;
        // Only a failure of its own is worth a record. That bytes are no
        // picture, or too large a one, is an answer.
        if let Err(PictureError::Other(why)) = &described {
            self.log_cap_error(TARGET, "info", why);
        }
        Ok(described.map(Into::into).map_err(Into::into))
    }

    fn start_transform(
        &mut self,
        image: Resource<BlobEntry>,
        output: OutputFormat,
        fit_within: Option<WitSize>,
    ) -> wasmtime::Result<Result<RequestId, StartError>> {
        let (table, owner) = match self.table_for_start() {
            Ok(allowed) => allowed,
            Err(refused) => return Ok(Err(refused)),
        };
        let output = PictureOutput::from(output);
        let fit_within = fit_within.map(ImageSize::from);
        if let Err(why) = check_transform(output, fit_within) {
            return Ok(Err(StartError::InvalidArgument(why.to_owned())));
        }
        let blob = self.blob(&image)?;
        let source = DecodeSource::Gadget(self.gadget_id.clone());
        let console = self.console.with_op(self.current_op);
        let work = Work::with_id(
            Kind::Transform,
            move |request| async move {
                let outcome =
                    transform_on(ImagePool::shared(), source, blob, output, fit_within).await;
                if let Err(PictureError::Other(why)) = &outcome {
                    console.with_thread(request_thread(request)).write(
                        Level::Warn,
                        TARGET,
                        format!("transforming a picture failed: {why}"),
                        Vec::new(),
                        None,
                    );
                }
                Outcome::Transform(outcome)
            },
            // Dropping the wait tells the job to end.
            Stop::Drop,
        );
        Ok(self.start_request(&table, work, owner))
    }

    fn take_transform(
        &mut self,
        request: RequestId,
    ) -> wasmtime::Result<Option<Result<TransformedImage, ImageError>>> {
        let taken = self
            .table_for_take()
            .and_then(|table| table.take(request, Kind::Transform));
        let Some(Outcome::Transform(result)) = taken else {
            return Ok(None);
        };
        Ok(Some(match result {
            Ok(transformed) => Ok(TransformedImage {
                content: self.hold_blob(Arc::new(MemoryBlob::new(transformed.bytes)))?,
                size: transformed.size.into(),
            }),
            Err(error) => Err(error.into()),
        }))
    }
}

#[cfg(test)]
#[path = "images_tests.rs"]
mod tests;
