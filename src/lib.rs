// Числовые литералы в вызовах egui (Stroke::new(1.0, ...), Margin::same(...)) намеренно
// выводятся как f32; предупреждение нового линта Rust о f32-фолбэке здесь не нужно.
#![allow(float_literal_f32_fallback)]

pub mod app;
pub mod avr;
pub mod devices;
pub mod flash;
pub mod schematic;
pub mod settings;
pub mod sim;
pub mod ui;
pub mod updater;

/// Версия приложения: `major.minor.<номер сборки>` (см. `build.rs`).
pub const VERSION: &str = updater::VERSION;
