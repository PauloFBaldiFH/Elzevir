// SPDX-License-Identifier: GPL-3.0-or-later
//! The beep and the vibration of a reading.

use wasm_bindgen::JsValue;
use web_sys::AudioContext;

thread_local! {
    // Browsers allow only a few contexts, so one serves every beep.
    static CONTEXT: Option<AudioContext> = AudioContext::new().ok();
}

/// A short high beep for a reading taken, a low one for a repeated item.
pub(crate) fn beep(taken: bool) {
    CONTEXT.with(|context| {
        if let Some(context) = context {
            // Without sound the reading still shows on the screen.
            let _ = play(context, if taken { 1200.0 } else { 300.0 });
        }
    });
}

/// The short vibration of a reading taken.
pub(crate) fn vibrate() {
    if let Some(window) = web_sys::window() {
        // A device that cannot vibrate answers `false`; the beep is enough there.
        window.navigator().vibrate_with_duration(50);
    }
}

fn play(context: &AudioContext, frequency: f32) -> Result<(), JsValue> {
    // The promise only says when the sound comes back on; the beep is queued.
    let _ = context.resume()?;
    let tone = context.create_oscillator()?;
    let volume = context.create_gain()?;
    tone.frequency().set_value(frequency);
    volume.gain().set_value(0.2);
    tone.connect_with_audio_node(&volume)?;
    volume.connect_with_audio_node(&context.destination())?;
    tone.start()?;
    tone.stop_with_when(context.current_time() + 0.12)
}
