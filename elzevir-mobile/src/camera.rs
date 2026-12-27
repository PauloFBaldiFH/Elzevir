// SPDX-License-Identifier: GPL-3.0-or-later
//! The camera of the device, open on the page while barcodes are read.

use std::time::Duration;

use gloo_timers::future::sleep;
use leptos::prelude::*;
use serde::Serialize;
use serde_json::json;
use serde_wasm_bindgen::Serializer;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    CanvasRenderingContext2d, DomException, HtmlCanvasElement, HtmlVideoElement, MediaDevices,
    MediaStream, MediaStreamConstraints, MediaStreamTrack, MediaStreamTrackState,
};

use crate::barcode::{Sightings, find};
use crate::screens::Shared;
use crate::text::t;

/// The rest between pictures, which leaves the page free to answer a touch.
const REST: Duration = Duration::from_millis(80);
/// The longest side of the picture searched. More only makes it slower.
const LONGEST: u32 = 1280;

/// Whether the browser of the app can open a camera at all.
pub(crate) fn exists() -> bool {
    // `navigator.mediaDevices` is missing where cameras are not allowed.
    devices().is_some()
}

fn devices() -> Option<MediaDevices> {
    let devices = web_sys::window()?.navigator().media_devices().ok()?;
    devices.is_object().then_some(devices)
}

/// An open camera. Letting it go closes it.
pub(crate) struct Camera {
    shared: Shared,
    stream: MediaStream,
    viewer: HtmlVideoElement,
    context: CanvasRenderingContext2d,
    sightings: Sightings,
}

impl Camera {
    /// Opens the camera on the page, asking the person if needed. The status
    /// line says why when it does not open.
    pub(crate) async fn open(shared: Shared) -> Option<Self> {
        match Self::start(shared).await {
            Ok(camera) => {
                shared.status.set(t("camera-aim"));
                shared.reading.set(true);
                Some(camera)
            }
            Err(error) => {
                let denied = error
                    .dyn_ref::<DomException>()
                    .is_some_and(|error| error.name() == "NotAllowedError");
                shared.status.set(t(if denied {
                    "camera-denied"
                } else {
                    "camera-failed"
                }));
                None
            }
        }
    }

    async fn start(shared: Shared) -> Result<Self, JsValue> {
        let wanted = json!({
            "facingMode": { "ideal": "environment" },
            "width": { "ideal": 1920 },
            "height": { "ideal": 1080 },
        });
        let constraints = MediaStreamConstraints::new();
        constraints.set_video(&wanted.serialize(&Serializer::json_compatible())?);
        let viewer = shared.viewer.get_untracked().ok_or(JsValue::NULL)?;
        let context = context()?;
        let devices = devices().ok_or(JsValue::NULL)?;
        let stream = JsFuture::from(devices.get_user_media_with_constraints(&constraints)?)
            .await?
            .unchecked_into::<MediaStream>();
        // From here on, leaving early closes the camera.
        let camera = Self {
            shared,
            stream,
            viewer,
            context,
            sightings: Sightings::default(),
        };
        camera.viewer.set_src_object(Some(&camera.stream));
        JsFuture::from(camera.viewer.play()?).await?;
        Ok(camera)
    }

    /// Waits for the next barcode. `None` when the person stopped the camera or
    /// the system took it away.
    pub(crate) async fn read(&mut self) -> Option<String> {
        while self.shared.reading.get_untracked() {
            if self.lost() {
                self.shared.status.set(t("camera-failed"));
                return None;
            }
            // A picture that cannot be taken is like one without a barcode.
            let code = self.look().ok().flatten();
            if let Some(code) = self.sightings.see(code, js_sys::Date::now()) {
                return Some(code);
            }
            sleep(REST).await;
        }
        None
    }

    fn lost(&self) -> bool {
        self.stream.get_video_tracks().iter().all(|track| {
            track.unchecked_into::<MediaStreamTrack>().ready_state() == MediaStreamTrackState::Ended
        })
    }

    fn look(&self) -> Result<Option<String>, JsValue> {
        let (width, height) = (self.viewer.video_width(), self.viewer.video_height());
        let longest = width.max(height);
        if longest == 0 {
            return Ok(None);
        }
        let shrink = |side: u32| {
            if longest > LONGEST {
                side * LONGEST / longest
            } else {
                side
            }
        };
        let (width, height) = (shrink(width), shrink(height));
        let canvas = self.context.canvas().ok_or(JsValue::NULL)?;
        if (canvas.width(), canvas.height()) != (width, height) {
            canvas.set_width(width);
            canvas.set_height(height);
        }
        let (across, down) = (f64::from(width), f64::from(height));
        self.context
            .draw_image_with_html_video_element_and_dw_and_dh(
                &self.viewer,
                0.0,
                0.0,
                across,
                down,
            )?;
        let picture = self.context.get_image_data(0.0, 0.0, across, down)?;
        Ok(find(&picture.data(), width, height))
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        for track in self.stream.get_tracks() {
            track.unchecked_into::<MediaStreamTrack>().stop();
        }
        self.viewer.set_src_object(None);
        self.shared.reading.set(false);
    }
}

/// A canvas off the page, kept in memory because its pixels are read each time.
fn context() -> Result<CanvasRenderingContext2d, JsValue> {
    let canvas: HtmlCanvasElement = document().create_element("canvas")?.unchecked_into();
    let options = json!({ "willReadFrequently": true });
    canvas
        .get_context_with_context_options(
            "2d",
            &options.serialize(&Serializer::json_compatible())?,
        )?
        .map(JsCast::unchecked_into)
        .ok_or(JsValue::NULL)
}
