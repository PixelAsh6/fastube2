// fastube-audio: UI-free audio core. Decode (symphonia 0.6), device management (cpal 0.18),
// ring-buffered decode-ahead, transition mixer (gapless / equal-power / linear / smart fade
// with the smart-switch modifier), samples-based position clock, queue model.
// Modules land in build order per HANDOVER.md M2 step plan.

pub mod clock;
pub mod decode;
pub mod device;
pub mod engine;
pub mod mix;
pub mod queue;
pub mod ring;
pub mod smart;
pub mod smtc;

pub use decode::extract_cover;
pub use engine::{AudioEngine, Event};
pub use mix::{Style, Transition};
pub use queue::{Queue, Section, Track};
pub use smtc::{SmtcButton, SmtcHandle};
