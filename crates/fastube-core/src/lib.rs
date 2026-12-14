// fastube-core: UI-free engine crate. Models, settings, InnerTube client, stream resolver
// (HLS fast path + yt-dlp fallback with EJS scripts for the future HTTPS path), image cache,
// session auth (SAPISIDHASH) + Credential Manager vault.

pub mod auth;
pub mod crash;
pub mod downloads;
pub mod ejs;
pub mod hls;
pub mod http;
pub mod images;
pub mod innertube;
pub mod lastfm;
pub mod lyrics;
pub mod models;
pub mod resolver;
pub mod rich_presence;
pub mod secrets;
pub mod settings;
pub mod spotify;
pub mod ytcfg;
pub mod ytdlp;

pub use auth::Auth;
pub use models::{
    AudioFormat, HomeSection, PlaylistPage, ResolverKind, SearchResults, StreamInfo, TrackMeta,
    VideoId, video_id_from_url,
};
pub use resolver::Resolver;
pub use settings::{Settings, data_dir};
