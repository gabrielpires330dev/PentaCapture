//! Núcleo do PentaCapture: detecção de partidas e highlights.

pub mod capture;
pub mod client;
pub mod engine;
pub mod events;
pub mod lcu;
pub mod library;
pub mod session;
pub mod settings;

pub use engine::{EngineConfig, EngineOutput, Highlight, HighlightEngine, KillType};
