//! Every plugin's own tests, each from `plugins/<name>/tests.rs` as a module
//! named after the plugin.
//!
//! They need `SUNBIRD_STAND_IN`, `SUNBIRD_EVENTS` and `SUNBIRD_PLUGINS`, as
//! [`plugin_harness::Paths::from_env`] reads them, which
//! `scripts/test-plugins.nu` sets up.

#[path = "../../../plugins/message-latency/tests.rs"]
mod message_latency;
#[path = "../../../plugins/quick-delete/tests.rs"]
mod quick_delete;
