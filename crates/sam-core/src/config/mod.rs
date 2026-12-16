//! Configuration registry module exports.
//!
//! @version 1.0.4
//! Changelog:
//! - 1.0.4 (2026-12-16): Register launch_defaults submodule for launcher and multi-instance settings.
//! - 1.0.3 (2026-12-15): Register network_and_region_defaults submodule.
//! - 1.0.2 (2026-12-13): Normalize changelog wording for public release.
//! - 1.0.1 (2026-12-13): Wire defaults submodule for static configuration descriptors.
//! - 1.0.0 (2026-12-13): Re-export ConfigDescriptor, ConfigRegistry, and ConfigValue.

mod defaults;
mod descriptor;
mod launch_defaults;
mod network_and_region_defaults;
mod registry;

pub use defaults::default_descriptors;
pub use descriptor::{ConfigDescriptor, ConfigValue};
pub use registry::ConfigRegistry;
