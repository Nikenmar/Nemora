//! Nemora desktop playback engine: decoding, rate conversion only when the device needs it, the
//! user's sound settings in float, and a WASAPI shared stream.

pub mod analysis;
pub mod decode;
pub mod dsp;
pub mod excerpt;
pub mod output;
pub mod parametric;
pub mod player;
pub mod render;
pub mod resample;
pub mod reverb;
pub mod source;
pub mod stretch;
pub mod telemetry;
#[cfg(test)]
mod transparency;
pub mod vari;
pub mod visuals;

pub use player::{Event, Player};
pub use telemetry::{TelemetrySnapshot, TrackStartTrace};
