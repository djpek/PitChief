//! PitChief: a native crew chief and spotter for Le Mans Ultimate.

pub mod audio;
pub mod ask;
pub mod chief;
#[cfg(target_os = "linux")]
pub mod listen;
pub mod lmu;
pub mod numbers;
pub mod pack;
pub mod runtime;
pub mod settings;
pub mod sim;
pub mod spotter;
pub mod ui;
pub mod voice;

#[cfg(test)]
mod chief_tests;
