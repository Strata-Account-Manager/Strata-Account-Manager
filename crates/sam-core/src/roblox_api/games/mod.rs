//! Roblox presence, coalescing batch fetcher, server list, VIP, region ping, and player finder exports.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Re-export all games and server exploration clients.

mod coalescing_batch;
mod player_finder;
mod presence_client;
mod region_ping_probe;
mod server_list;
mod vip_resolver;

pub use coalescing_batch::{
    CoalescingBatchFetcher, MAX_PLACE_DETAILS_BATCH_SIZE, MAX_THUMBNAIL_BATCH_SIZE,
    PlaceDetailSummary, ThumbnailBatchRequestItem, ThumbnailBatchResponseItem,
};
pub use player_finder::{PlayerFinderMatch, PlayerFinderScanner};
pub use presence_client::{
    MAX_PRESENCE_BATCH_SIZE, PresenceBatchClient, UserPresenceSnapshot, UserPresenceType,
};
pub use region_ping_probe::{ServerRegionPingProbe, ServerRegionProbeResult};
pub use server_list::{
    GameServerEntry, ServerListClient, ServerListPage, ServerListingKind, ServerSortOrder,
    ShuffleServerSelector,
};
pub use vip_resolver::{PrivateServerInvitePrivacy, ResolvedVipServer, VipServerLinkResolver};
