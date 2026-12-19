//! Mounts `src/pi_pipeline.rs` so its unit tests run even though the module
//! is not declared in `lib.rs` yet (nothing in the app reaches it).
//!
//! `cargo test pi_pipeline` picks this target up by name. Once the module is
//! wired into the app, this file can be deleted: the module's own
//! `#[cfg(test)]` tests then run as part of the lib's unit tests.

#[allow(dead_code)] // `post_pipeline` has no caller yet
#[path = "../src/pi_pipeline.rs"]
mod pi_pipeline;
