// fastube-core: UI-free engine crate. Models, settings, InnerTube client, stream resolver
// (EJS fast path + yt-dlp fallback), image cache. Modules land in M3 build order.

pub mod models;
pub mod settings;

pub use models::{
    AudioFormat, ResolverKind, SearchResults, StreamInfo, TrackMeta, VideoId, video_id_from_url,
};
pub use settings::{Settings, data_dir};
