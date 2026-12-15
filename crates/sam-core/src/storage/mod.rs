//! Atomic vault storage, ephemeral media thumbnail cache, and Top 20 charts cache exports.
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-15): Export MediaCacheStore and TopChartsCache for silent client-side thumbnail & Top 20 caching with auto-eviction.
//! - 1.0.1 (2026-12-13): Remove internal contract tag from module docs.
//! - 1.0.0 (2026-12-13): Re-export AtomicVaultStore, VaultPayloadV1, and VaultRepository.

mod atomic_vault_store;
mod media_cache_store;
mod top_charts_cache;

pub use atomic_vault_store::{
    AtomicVaultStore, VAULT_PAYLOAD_SCHEMA_VERSION, VaultPayloadV1, VaultRepository,
};
pub use media_cache_store::{
    DEFAULT_MEDIA_CACHE_MAX_BYTES, MAX_CACHED_IMAGE_BYTES, MediaCacheStore, MediaEvictionReport,
};
pub use top_charts_cache::{
    CachedTopExperience, DEFAULT_TOP_CHARTS_TTL_SECS, TopChartsCache, TopChartsSnapshot,
};
