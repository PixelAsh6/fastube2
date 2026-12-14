// The root view: state, actions, and the frame composition.

use crate::palette_cmd::Cmd;
use crate::state::{Clock, Route, Toast, history_push};
use crate::theme::{Accent, Theme, ThemeMode};
use fastube_audio::{AudioEngine, Event as AudioEvent, SmtcButton};
use gpui::prelude::*;
use gpui::{
    App, Context, Entity, FocusHandle, Focusable, KeyBinding, Render, Window, actions, div,
    linear_color_stop, linear_gradient,
};
use gpui_kit::component::input::InputState;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

actions!(
    fastube,
    [
        OpenPalette,
        CloseOverlay,
        SwitchOutputAB,
        ToggleFullscreen,
        ToggleFsQueue
    ]
);

pub type ResolveEvent = Result<fastube_core::StreamInfo, String>;
pub type CoverEvent = (String, Vec<u8>);
pub type SearchHit = (fastube_core::TrackMeta, Option<Vec<u8>>);

/// One entry of the play queue: a stream (video id) or a local file ("file:<path>").
#[derive(Clone, Debug)]
pub struct QueueTrack {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub duration_secs: Option<f64>,
    pub cover_url: Option<String>,
}

impl QueueTrack {
    pub fn from_meta(meta: &fastube_core::TrackMeta) -> Self {
        Self {
            id: meta.id.clone(),
            title: meta.title.clone(),
            artist: meta.artist.clone(),
            duration_secs: meta.duration_secs,
            cover_url: meta.cover_url.clone(),
        }
    }

    pub fn from_file(path: &std::path::Path) -> Self {
        Self {
            id: format!("file:{}", path.to_string_lossy()),
            title: track_label(path),
            artist: String::new(),
            duration_secs: None,
            cover_url: None,
        }
    }
}

/// One entry of a transient context menu.
#[derive(Clone)]
pub struct MenuItem {
    pub label: String,
    pub icon: &'static str,
    pub action: MenuAction,
}

/// A context menu: click position + plain-data items (actions run centrally).
#[derive(Clone)]
pub struct MenuState {
    pub x: f32,
    pub y: f32,
    pub items: Vec<MenuItem>,
}

#[derive(Clone)]
pub enum MenuAction {
    PlayNext(QueueTrack),
    Append(QueueTrack),
    AppendAll(Vec<QueueTrack>),
    Download(Vec<QueueTrack>),
    CopyText(String),
    PinOutput {
        name: String,
        slot: usize,
        clear: bool,
    },
    /// Settings dropdown picked an option; `slot` selects which setting.
    PickOption {
        slot: u8,
        value: String,
    },
}

/// Client-side playlist row sort.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SortMode {
    #[default]
    PlaylistOrder,
    Title,
    Artist,
    Duration,
}

impl SortMode {
    pub fn label(self) -> &'static str {
        match self {
            SortMode::PlaylistOrder => "Playlist order",
            SortMode::Title => "Title",
            SortMode::Artist => "Artist",
            SortMode::Duration => "Duration",
        }
    }

    pub fn next(self) -> Self {
        match self {
            SortMode::PlaylistOrder => SortMode::Title,
            SortMode::Title => SortMode::Artist,
            SortMode::Artist => SortMode::Duration,
            SortMode::Duration => SortMode::PlaylistOrder,
        }
    }
}

/// Converts parsed catalog rows into queue entries.
pub fn queue_from_metas(metas: &[fastube_core::TrackMeta]) -> Vec<QueueTrack> {
    metas.iter().map(QueueTrack::from_meta).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum RepeatMode {
    #[default]
    Off,
    All,
    One,
}
pub type SearchEvent = Result<Vec<SearchHit>, String>;
/// A parsed shelf section (title, strapline, layout kind, items); items are
/// plain TrackMeta (covers load lazily into the art cache, not inline).
pub type FeedSection = fastube_core::models::HomeSection;
/// Home feed payload: the API chip cloud + shelf sections.
pub type FeedEvent = Result<(Vec<fastube_core::models::MoodChip>, Vec<FeedSection>), String>;
/// Explore payloads arrive as plain tuples from three parallel workers.
pub type ExploreEvent = (Vec<FeedSection>, Vec<fastube_core::models::MoodLink>);
/// account/account_menu result: display name + avatar url.
pub type AccountEvent = Result<(String, Option<String>), String>;

#[derive(Clone, Copy)]
enum ExploreJob {
    Charts,
    NewReleases,
    Moods,
}
pub type PlaylistEvent = Result<fastube_core::PlaylistPage, String>;
/// Ok(true) = signed in, Ok(false) = cancelled, Err = helper failed.
pub type SigninEvent = Result<bool, String>;
pub type LibraryEvent = Result<(Vec<FeedSection>, Vec<fastube_core::TrackMeta>), String>;
pub type LyricsEvent = Result<Option<fastube_core::lyrics::Lyrics>, String>;
/// One doubtful match awaiting a pick (or a skip).
#[derive(Clone)]
pub struct ReviewItem {
    pub track_title: String,
    pub track_artist: String,
    pub candidates: Vec<fastube_core::TrackMeta>,
    /// Index into candidates; None = skipped.
    pub picked: Option<usize>,
}

pub type DownloadJob = fastube_core::downloads::DownloadJob;
pub type DownloadEvent = fastube_core::downloads::DownloadEvent;

/// Everything the M3 resolver needs to talk back to the UI, created in main and handed in.
pub struct ResolveChannels {
    pub resolver: Option<std::sync::Arc<fastube_core::Resolver>>,
    pub resolve: (Sender<ResolveEvent>, Receiver<ResolveEvent>),
    pub covers: (Sender<CoverEvent>, Receiver<CoverEvent>),
    pub search: (Sender<SearchEvent>, Receiver<SearchEvent>),
    pub feed: (Sender<FeedEvent>, Receiver<FeedEvent>),
    pub playlist: (Sender<PlaylistEvent>, Receiver<PlaylistEvent>),
    pub signin: (Sender<SigninEvent>, Receiver<SigninEvent>),
    pub library: (Sender<LibraryEvent>, Receiver<LibraryEvent>),
    pub lyrics: (Sender<LyricsEvent>, Receiver<LyricsEvent>),
    pub downloads: (Sender<DownloadJob>, Receiver<DownloadEvent>),
}

/// How an open should hand the transition engine: a user-initiated switch may crossfade,
/// an end-of-track auto-advance must not fade in from a drained ring.
#[derive(Clone, Copy, PartialEq, Eq)]
enum OpenStyle {
    Fading,
    /// Manual switch: crossfade starts now, no audible-end wait.
    Immediate,
}

pub struct AppView {
    // navigation
    pub history: Vec<Route>,
    pub hist_pos: usize,
    // theme
    pub mode: ThemeMode,
    pub accent: Accent,
    pub accent_anim: Option<(Instant, u32, u32)>,
    // shell
    pub folded: bool,
    // playback (demo clock; the real engine replaces it when --file is passed)
    pub clock: Clock,
    pub audio: Option<AudioEngine>,
    pub audio_rx: Option<Receiver<AudioEvent>>,
    pub audio_playlist: Vec<PathBuf>,
    pub audio_idx: usize,
    // M3 YouTube resolver: thread-side resolve jobs, results + covers back via channels
    pub resolver: Option<std::sync::Arc<fastube_core::Resolver>>,
    pub resolve_tx: Option<Sender<ResolveEvent>>,
    pub resolve_rx: Option<Receiver<ResolveEvent>>,
    pub cover_tx: Option<Sender<CoverEvent>>,
    pub cover_rx: Option<Receiver<CoverEvent>>,
    pub current_stream: Option<fastube_core::StreamInfo>,
    pub search_tx: Option<Sender<SearchEvent>>,
    pub search_rx: Option<Receiver<SearchEvent>>,
    pub search_results: Option<Vec<SearchHit>>,
    pub feed_tx: Option<Sender<FeedEvent>>,
    pub feed_rx: Option<Receiver<FeedEvent>>,
    /// Explore tab data; fetched lazily on first visit, per-fetch receiver.
    pub explore_feed: Option<Vec<FeedSection>>,
    pub explore_rx: Option<Receiver<ExploreEvent>>,
    /// The API chip cloud of the current home feed (re-browses home on click).
    pub home_chips: Vec<fastube_core::models::MoodChip>,
    /// Explore moods & genres buttons (label + browse params).
    pub explore_moods: Vec<fastube_core::models::MoodLink>,
    /// Horizontal scroll handles for the home card carousels (arrow paging).
    pub carousel_handles: std::collections::HashMap<String, gpui::ScrollHandle>,
    /// The signed-in saved playlists (sidebar list, "Owner - N tracks" lines).
    pub saved_playlists: Vec<fastube_core::TrackMeta>,
    /// Google account display name + avatar URL (corner cluster photo).
    pub account_name: String,
    pub account_photo: Option<String>,
    account_rx: Option<Receiver<AccountEvent>>,
    /// Cover URLs already queued for the lazy fetcher (no duplicate threads).
    pending_covers: std::collections::HashSet<String>,
    /// Open context menu (playlist page rows and headers).
    pub menu: Option<MenuState>,
    /// Playlist row sort (client-side).
    pub playlist_sort: SortMode,
    /// Settings search input (filters the nav in the full-window settings).
    pub settings_search: Entity<InputState>,
    pub home_feed: Option<Vec<FeedSection>>,
    pub playlist_tx: Option<Sender<PlaylistEvent>>,
    pub playlist_rx: Option<Receiver<PlaylistEvent>>,
    pub playlist_page: Option<fastube_core::PlaylistPage>,
    pub playlist_loading: bool,
    pub signin_tx: Option<Sender<SigninEvent>>,
    pub signin_rx: Option<Receiver<SigninEvent>>,
    pub signed_in: bool,
    pub library_tx: Option<Sender<LibraryEvent>>,
    pub library_rx: Option<Receiver<LibraryEvent>>,
    pub library_feed: Option<Vec<FeedSection>>,
    pub library_failed: bool,
    pub library_tab: usize,
    // M5 lyrics: fetched per track on a worker thread; key = stream id or local path.
    pub lyrics_tx: Option<Sender<LyricsEvent>>,
    pub lyrics_rx: Option<Receiver<LyricsEvent>>,
    pub lyrics: Option<fastube_core::lyrics::Lyrics>,
    pub lyrics_loading: bool,
    pub lyrics_key: Option<String>,
    pub lyrics_scroll: gpui::UniformListScrollHandle,
    /// Last line index the fullscreen lyric pane scrolled to (skip repeat scroll calls).
    pub fs_scroll_target: Option<usize>,
    /// Set by manual switches (next/prev/queue click): the pending open must crossfade
    /// NOW instead of waiting for the old track's audible end (smart switch).
    pub pending_hard_open: bool,
    /// Shortcut rebind capture: Some(slot id) while waiting for the next keystroke.
    /// Slots: 1 = fullscreen, 2 = queue column, 3 = output A/B flip.
    pub rebinding: Option<u8>,
    // M7 downloads: job sender to the manager thread, events back, cached index.
    pub download_tx: Option<Sender<DownloadJob>>,
    pub download_rx: Option<Receiver<DownloadEvent>>,
    pub downloads: Vec<fastube_core::downloads::DownloadEntry>,
    // M7 Spotify import: transfer worker events + cancel handle + progress snapshot.
    pub transfer_tx: Sender<fastube_core::spotify::TransferEvent>,
    pub transfer_rx: Receiver<fastube_core::spotify::TransferEvent>,
    pub transfer_handle_tx: Sender<fastube_core::spotify::TransferHandle>,
    pub transfer_handle_rx: Receiver<fastube_core::spotify::TransferHandle>,
    pub transfer_cancel: Option<fastube_core::spotify::TransferHandle>,
    /// (index, total, matched, doubtful, not_found, current title)
    pub transfer_progress: Option<(usize, usize, usize, usize, usize, String)>,
    pub transfer_done: Option<String>,
    pub spotify_signed_in: bool,
    pub signin_is_spotify: bool,
    pub spotify_link: Entity<InputState>,
    // M10 integration config inputs (Settings > Connections).
    pub discord_id_input: Entity<InputState>,
    pub lastfm_key_input: Entity<InputState>,
    pub lastfm_secret_input: Entity<InputState>,
    // M8 LAN remote: server handle + last snapshot push cadence.
    pub remote: Option<fastube_remote::RemoteHandle>,
    pub remote_snapshot_last: Option<Instant>,
    pub party_room_code: Option<String>,
    // M10 tray: events from the tray thread (Show/Quit) + its shutdown handle.
    // Art-derived accent (overrides the named accent while a track is playing).
    pub art_accent: Option<(u32, u32)>,
    // Volume percent typed directly into the player bar.
    pub volume_input: Entity<InputState>,
    pub volume_sub: Option<gpui::Subscription>,
    pub search_sub: Option<gpui::Subscription>,
    pub tray_rx: Option<Receiver<crate::tray::TrayEvent>>,
    pub tray_shutdown: Option<Sender<()>>,
    pub close_to_tray: bool,
    // M10 integrations: Discord presence worker + Last.fm scrobbling bookkeeping.
    pub rpc_tx: Option<Sender<fastube_core::rich_presence::PresenceEvent>>,
    pub scrobble_creds: Option<fastube_core::lastfm::Credentials>,
    /// Unix seconds when the current track started (scrobble timestamp).
    pub scrobble_started_at: Option<u64>,
    /// (artist, track, album, duration) of the current track for the scrobble.
    pub scrobble_meta: Option<(String, String, String, f64)>,
    // Spotify import review: doubtful matches awaiting a pick (M7 follow-through).
    pub review_items: Vec<ReviewItem>,
    pub review_playlist_id: Option<String>,
    // M9 guest mode: joined another host; in-sync local playback mirrors the host.
    pub guest: Option<fastube_remote::iroh_tx::GuestHandle>,
    pub guest_last_video: Option<String>,
    pub invite_input: Entity<InputState>,
    // M6 fullscreen: F toggles, Q animates the queue column in, Esc returns.
    pub fullscreen: bool,
    pub fs_queue: bool,
    pub hotkey_rx: Option<Receiver<()>>,
    // SMTC: OS transport buttons + push throttles (timeline every 5 s per MS guidance)
    pub smtc_btns: Option<Receiver<SmtcButton>>,
    pub smtc_timeline_last: Option<Instant>,
    pub smtc_last_playing: bool,
    pub smtc_meta_track: usize,
    pub volume: i32,
    pub muted: bool,
    pub shuffle: bool,
    pub repeat_mode: RepeatMode,
    /// Autoplay similar songs (radio) once the queue runs out.
    pub autoplay: bool,
    /// The real play queue (streams + local files), "Up next" panel data.
    pub queue: Vec<QueueTrack>,
    pub queue_idx: usize,
    /// Where the queue came from ("Playing from X").
    pub queue_source: String,
    /// Radio top-up results (autoplay) awaiting drain.
    radio_rx: Option<Receiver<Vec<QueueTrack>>>,
    /// True while the radio top-up should continue playback when it lands.
    radio_pending_play: bool,
    pub lyrics_lit: bool,
    pub queue_lit: bool,
    // quick-switch A/B pins (set by right-clicking a device in the popup) + which is active
    pub device_pins: [Option<String>; 2],
    pub active_pin: usize,
    // transition config (pushed to the engine; applies to the NEXT transition only)
    pub transition: fastube_audio::Transition,
    // overlays
    pub devices_open: bool,
    pub party_open: bool,
    pub settings_open: bool,
    pub settings_tab: usize,
    pub palette_open: bool,
    pub toasts: Vec<Toast>,
    // inputs
    pub search: Entity<InputState>,
    pub filter: Entity<InputState>,
    pub pal_input: Entity<InputState>,
    // Keybindings dispatch through the focus path: without a focused handle, Ctrl+K and
    // Esc never fire (found by the UI audit; the bindings existed but nothing had focus).
    pub focus: FocusHandle,
    /// Win32 HWND for the drag/maximize tricks (gpui leaves both unimplemented here).
    pub hwnd: isize,
    /// Embedded cover art cache for the local playlist.
    pub art: crate::art::ArtCache,
}

impl Focusable for AppView {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl AppView {
    pub fn new(
        window: &mut Window,
        cx: &mut App,
        audio: Option<(AudioEngine, Receiver<AudioEvent>)>,
        playlist: Vec<PathBuf>,
        hotkey_rx: Receiver<()>,
        resolve: ResolveChannels,
    ) -> Self {
        let ResolveChannels {
            resolver,
            resolve: (resolve_tx, resolve_rx),
            covers: (cover_tx, cover_rx),
            search: (search_tx, search_rx),
            feed: (feed_tx, feed_rx),
            playlist: (playlist_tx, playlist_rx),
            signin: (signin_tx, signin_rx),
            library: (library_tx, library_rx),
            lyrics: (lyrics_tx, lyrics_rx),
            downloads: (download_tx, download_rx),
        } = resolve;
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search songs, albums, artists"));
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder("Find in this list"));
        let pal_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Search pages, settings, playlists and actions")
        });
        let (audio, audio_rx) = match audio {
            Some((eng, rx)) => (Some(eng), Some(rx)),
            None => (None, None),
        };
        let first_track = playlist.first().cloned();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        // Explicit trait call: the inherent window_handle() returns AnyWindowHandle.
        // gpui's Window implements HasWindowHandle; the Win32 variant carries the HWND.
        #[allow(deprecated)] // WindowHandle's raw access goes through the deprecated shim
        let hwnd = raw_window_handle::HasWindowHandle::window_handle(window)
            .ok()
            .and_then(|h| raw_window_handle::HasRawWindowHandle::raw_window_handle(&h).ok())
            .and_then(|raw| match raw {
                raw_window_handle::RawWindowHandle::Win32(w) => Some(w.hwnd.get()),
                _ => None,
            })
            .unwrap_or(0);
        // SMTC: bind the OS transport controls to this window (engine-only, --file mode).
        let smtc_btns = if let Some(eng) = audio.as_ref() {
            match eng.start_smtc(hwnd) {
                Ok(rx) => Some(rx),
                Err(e) => {
                    eprintln!("smtc unavailable: {e}");
                    None
                }
            }
        } else {
            None
        };
        // Restore the YouTube session from the Credential Manager vault (signed-in mode).
        let signed_in = match fastube_core::secrets::load() {
            Ok(Some(header)) => match fastube_core::Auth::from_cookie_header(&header) {
                Some(auth) => {
                    fastube_core::innertube::set_session(Some(auth));
                    true
                }
                None => false,
            },
            _ => false,
        };
        let spotify_signed_in =
            fastube_core::secrets::load_target(fastube_core::secrets::SPOTIFY_TARGET)
                .map(|c| c.is_some())
                .unwrap_or(false);
        // Integrations (M10): both inert until configured in Settings > Connections.
        let settings = fastube_core::Settings::load();
        let rpc_tx = if settings.discord_enabled && !settings.discord_client_id.is_empty() {
            match fastube_core::rich_presence::start_worker(settings.discord_client_id.clone()) {
                Ok(tx) => Some(tx),
                Err(e) => {
                    eprintln!("rpc worker unavailable: {e}");
                    None
                }
            }
        } else {
            None
        };
        let scrobble_creds = if settings.lastfm_enabled
            && !settings.lastfm_api_key.is_empty()
            && !settings.lastfm_api_secret.is_empty()
        {
            Some(fastube_core::lastfm::Credentials {
                api_key: settings.lastfm_api_key.clone(),
                api_secret: settings.lastfm_api_secret.clone(),
            })
        } else {
            None
        };
        let (tray_rx, tray_shutdown) = if settings.close_to_tray {
            match crate::tray::start() {
                Ok(handle) => (Some(handle.events), Some(handle.shutdown)),
                Err(e) => {
                    eprintln!("tray unavailable: {e}");
                    (None, None)
                }
            }
        } else {
            (None, None)
        };
        let close_to_tray = settings.close_to_tray;
        let start_route = match settings.start_page.as_str() {
            "Explore" => Route::Explore,
            "Library" => Route::Library,
            _ => Route::Home,
        };
        let autoplay = settings.autoplay;
        let (transfer_tx, transfer_rx) = std::sync::mpsc::channel();
        let (transfer_handle_tx, transfer_handle_rx) = std::sync::mpsc::channel();
        let spotify_link =
            cx.new(|cx| InputState::new(window, cx).placeholder("Paste a Spotify playlist link"));
        let volume_input = cx.new(|cx| InputState::new(window, cx).placeholder("35"));
        let settings_search =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search settings"));
        let mut view = Self {
            history: vec![start_route],
            hist_pos: 0,
            mode: ThemeMode::Dark,
            accent: Accent::Purple,
            accent_anim: None,
            folded: false,
            clock: Clock::new_paused(0., 0.),
            audio,
            audio_rx,
            audio_playlist: playlist,
            audio_idx: 0,
            repeat_mode: RepeatMode::Off,
            autoplay,
            queue: Vec::new(),
            queue_idx: 0,
            queue_source: String::new(),
            radio_rx: None,
            radio_pending_play: false,
            resolver,
            resolve_tx: Some(resolve_tx),
            resolve_rx: Some(resolve_rx),
            cover_tx: Some(cover_tx),
            cover_rx: Some(cover_rx),
            current_stream: None,
            search_tx: Some(search_tx),
            search_rx: Some(search_rx),
            search_results: None,
            feed_tx: Some(feed_tx),
            feed_rx: Some(feed_rx),
            home_feed: None,
            home_chips: Vec::new(),
            explore_moods: Vec::new(),
            carousel_handles: std::collections::HashMap::new(),
            explore_feed: None,
            explore_rx: None,
            saved_playlists: Vec::new(),
            account_name: String::new(),
            account_photo: None,
            account_rx: None,
            pending_covers: std::collections::HashSet::new(),
            menu: None,
            playlist_sort: SortMode::default(),
            settings_search,
            playlist_tx: Some(playlist_tx),
            playlist_rx: Some(playlist_rx),
            playlist_page: None,
            signin_tx: Some(signin_tx),
            signin_rx: Some(signin_rx),
            signed_in,
            library_tx: Some(library_tx),
            library_rx: Some(library_rx),
            library_feed: None,
            library_failed: false,
            library_tab: 0,
            lyrics_tx: Some(lyrics_tx),
            lyrics_rx: Some(lyrics_rx),
            lyrics: None,
            lyrics_loading: false,
            lyrics_key: None,
            lyrics_scroll: gpui::UniformListScrollHandle::new(),
            fs_scroll_target: None,
            pending_hard_open: false,
            rebinding: None,
            download_tx: Some(download_tx),
            download_rx: Some(download_rx),
            downloads: fastube_core::downloads::load_index(),
            transfer_tx,
            transfer_rx,
            transfer_handle_tx,
            transfer_handle_rx,
            transfer_cancel: None,
            transfer_progress: None,
            transfer_done: None,
            spotify_signed_in,
            signin_is_spotify: false,
            spotify_link,
            art_accent: None,
            volume_input,
            volume_sub: None,
            search_sub: None,
            remote: None,
            remote_snapshot_last: None,
            party_room_code: None,
            tray_rx,
            tray_shutdown,
            close_to_tray,
            rpc_tx,
            scrobble_creds,
            scrobble_started_at: None,
            scrobble_meta: None,
            review_items: Vec::new(),
            review_playlist_id: None,
            guest: None,
            guest_last_video: None,
            invite_input: cx
                .new(|cx| InputState::new(window, cx).placeholder("Paste a party invite id")),
            discord_id_input: cx
                .new(|cx| InputState::new(window, cx).placeholder("Discord application client id")),
            lastfm_key_input: cx
                .new(|cx| InputState::new(window, cx).placeholder("Last.fm API key")),
            lastfm_secret_input: cx
                .new(|cx| InputState::new(window, cx).placeholder("Last.fm API shared secret")),
            fullscreen: false,
            fs_queue: false,
            playlist_loading: false,
            hotkey_rx: Some(hotkey_rx),
            smtc_btns,
            smtc_timeline_last: None,
            smtc_last_playing: false,
            smtc_meta_track: usize::MAX,
            hwnd,
            art: crate::art::ArtCache::new(),
            volume: 35,
            muted: false,
            shuffle: false,
            lyrics_lit: false,
            queue_lit: fastube_core::Settings::load().queue_open,
            device_pins: [None, None],
            active_pin: 0,
            transition: fastube_audio::Transition::default(),
            devices_open: false,
            party_open: false,
            settings_open: false,
            settings_tab: 0,
            palette_open: false,
            toasts: Vec::new(),
            search,
            filter,
            pal_input,
            focus,
        };
        // Anonymous home feed kick-off; results arrive on the feed channel.
        view.fetch_home_feed();
        // M2 golden path: --file <path-or-folder> opens the first track immediately.
        if let Some(eng) = view.audio.as_ref()
            && let Some(first) = first_track
            && let Err(e) = eng.open_file(&first)
        {
            eprintln!("open {}: {e}", first.display());
        }
        view
    }

    // ---------- M2 engine helpers ----------

    pub fn audio_active(&self) -> bool {
        self.audio.is_some()
    }

    pub fn audio_playing(&self) -> bool {
        self.audio.as_ref().is_some_and(|e| e.playing())
    }

    /// (position, duration) from the engine; falls back to the demo clock.
    pub fn audio_pos_dur(&self) -> (f64, f64) {
        match self.audio.as_ref() {
            Some(eng) => {
                let dur = eng.duration_secs();
                (eng.position_secs(), if dur > 0.0 { dur } else { 1.0 })
            }
            None => (self.clock.position(), self.clock.dur),
        }
    }

    pub fn audio_toggle(&mut self) {
        if let Some(eng) = self.audio.as_ref() {
            if eng.playing() {
                eng.pause();
            } else {
                eng.play();
            }
        } else {
            self.clock.toggle();
        }
    }

    pub fn audio_seek_frac(&mut self, frac: f64) {
        let (_, dur) = self.audio_pos_dur();
        match self.audio.as_ref() {
            Some(eng) => eng.seek_secs(dur * frac.clamp(0., 1.)),
            None => self.clock.seek(dur * frac.clamp(0., 1.)),
        }
    }

    /// Pushes volume/mute state to the engine after any change.
    pub fn audio_push_gain(&mut self) {
        if let Some(eng) = self.audio.as_ref() {
            eng.set_volume(self.volume as f32 / 100.0);
            eng.set_muted(self.muted);
        }
    }

    /// Current track label: streamed track metadata wins, else the local file name
    /// ("Artist - Title.ext" is the yt-dlp download convention).
    pub fn now_playing_label(&self) -> (String, String) {
        if let Some(s) = self.current_stream.as_ref() {
            return (s.title.clone(), s.artist.clone());
        }
        match self.audio_playlist.get(self.audio_idx) {
            Some(path) => {
                let stem = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default();
                match stem.split_once(" - ") {
                    Some((artist, title)) => (title.trim().to_string(), artist.trim().to_string()),
                    None => (stem.clone(), String::new()),
                }
            }
            None => ("Nothing playing".to_string(), String::new()),
        }
    }

    /// Decoded cover for the current track (stream URL cache first, then embedded).
    pub fn current_cover(&self) -> Option<std::sync::Arc<gpui::RenderImage>> {
        if let Some(s) = self.current_stream.as_ref()
            && let Some(url) = s.covers.first()
            && let Some(img) = self.art.get_by_key(url)
        {
            return Some(img);
        }
        self.audio_playlist
            .get(self.audio_idx)
            .and_then(|p| self.art.get(p))
    }

    fn open_slot(&mut self, idx: usize, style: OpenStyle) {
        let len = self.audio_playlist.len();
        if len == 0 {
            self.toast("Launch with --file <folder> for local playback");
            return;
        }
        let idx = idx % len;
        let path = self.audio_playlist[idx].clone();
        // Engine ops borrow self.audio; finish them before touching &mut self again.
        let opened = self.audio.as_ref().map(|eng| {
            let result = match style {
                OpenStyle::Immediate => eng.open_file_immediate(&path),
                OpenStyle::Fading => eng.open_file(&path),
            };
            let dur = eng.duration_secs();
            (result, dur)
        });
        let Some((opened, dur)) = opened else {
            self.toast("No audio engine available");
            return;
        };
        match opened {
            Ok(()) => {
                self.audio_idx = idx;
                let stem = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let (title, artist) = match stem.split_once(" - ") {
                    Some((a, t)) => (t.trim().to_string(), a.trim().to_string()),
                    None => (stem.clone(), String::new()),
                };
                self.fetch_lyrics_for(
                    path.to_string_lossy().into_owned(),
                    &title,
                    &artist,
                    (dur > 0.0).then_some(dur),
                );
                self.track_changed(&title, &artist, "", dur);
                // Embedded cover -> art cache + accent pipeline (path-keyed).
                if let Some(cover_tx) = self.cover_tx.clone() {
                    let path_for_cover = path.clone();
                    std::thread::Builder::new()
                        .name("fastube-local-cover".into())
                        .spawn(move || {
                            if let Some(bytes) =
                                fastube_audio::decode::extract_cover(&path_for_cover)
                            {
                                cover_tx
                                    .send((path_for_cover.to_string_lossy().into_owned(), bytes))
                                    .ok();
                            }
                        })
                        .ok();
                }
            }
            Err(e) => self.toast(format!("Open failed: {e}")),
        }
    }

    /// Clicking a mix/cover tile: plays that slot from the local playlist (fixtures become
    /// real catalog entries in M4).
    pub fn play_local_slot(&mut self, slot: usize) {
        if slot < self.queue.len() {
            self.queue_jump(slot);
            return;
        }
        self.open_slot(slot, OpenStyle::Fading);
    }

    /// Palette search: live YouTube Music results on the Search route, covers fetched on
    /// the worker thread, click = resolve + play via play_url.
    pub fn search_youtube(&mut self, query: String) {
        let Some(search_tx) = self.search_tx.clone() else {
            return;
        };
        self.navigate(crate::state::Route::Search);
        self.toast(format!("Searching: {query}"));
        std::thread::Builder::new()
            .name("fastube-search".into())
            .spawn(
                move || match fastube_core::innertube::search_songs(&query) {
                    Ok(mut results) => {
                        let hits: Vec<SearchHit> = results
                            .songs
                            .drain(..10)
                            .map(|meta| {
                                let bytes = meta
                                    .cover_url
                                    .as_deref()
                                    .and_then(fastube_core::images::fetch_cover);
                                (meta, bytes)
                            })
                            .collect();
                        search_tx.send(Ok(hits)).ok();
                    }
                    Err(e) => {
                        search_tx.send(Err(e)).ok();
                    }
                },
            )
            .ok();
    }

    /// Anonymous home feed: fetched once at startup and again per chip selection.
    pub fn fetch_home_feed(&mut self) {
        self.fetch_home_feed_params(None);
    }

    pub fn fetch_home_feed_params(&mut self, params: Option<String>) {
        let Some(feed_tx) = self.feed_tx.clone() else {
            return;
        };
        std::thread::Builder::new()
            .name("fastube-feed".into())
            .spawn(
                move || match fastube_core::innertube::browse_home(params.as_deref()) {
                    Ok(feed) => {
                        feed_tx.send(Ok((feed.chips, feed.sections))).ok();
                    }
                    Err(e) => {
                        feed_tx.send(Err(e)).ok();
                    }
                },
            )
            .ok();
    }

    /// Explore tab: charts + new releases + moods fetched in parallel (ytm-rs shape).
    pub fn fetch_explore(&mut self) {
        if self.explore_feed.is_some() || self.explore_rx.is_some() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel::<ExploreEvent>();
        self.explore_rx = Some(rx);
        for job in [
            ExploreJob::Charts,
            ExploreJob::NewReleases,
            ExploreJob::Moods,
        ] {
            let tx = tx.clone();
            std::thread::Builder::new()
                .name("fastube-explore".into())
                .spawn(move || match job {
                    ExploreJob::Charts => {
                        let out = fastube_core::innertube::browse_charts().unwrap_or_default();
                        tx.send((out, Vec::new())).ok();
                    }
                    ExploreJob::NewReleases => {
                        let out = match fastube_core::innertube::browse_new_releases() {
                            Ok(section) => vec![section],
                            Err(_) => Vec::new(),
                        };
                        tx.send((out, Vec::new())).ok();
                    }
                    ExploreJob::Moods => {
                        let out = fastube_core::innertube::browse_moods().unwrap_or_default();
                        tx.send((Vec::new(), out)).ok();
                    }
                })
                .ok();
        }
    }

    /// A mood/genre category page fills the explore feed.
    pub fn fetch_mood_category(&mut self, params: String) {
        if self.explore_rx.is_some() {
            return;
        }
        self.explore_feed = None;
        self.explore_moods = Vec::new();
        let (tx, rx) = std::sync::mpsc::channel::<ExploreEvent>();
        self.explore_rx = Some(rx);
        std::thread::Builder::new()
            .name("fastube-mood".into())
            .spawn(move || {
                let out =
                    fastube_core::innertube::browse_mood_category(&params).unwrap_or_default();
                tx.send((out, Vec::new())).ok();
            })
            .ok();
        self.toast("Loading the mood page...");
    }

    fn drain_explore_events(&mut self) -> usize {
        let Some(rx) = self.explore_rx.take() else {
            return 0;
        };
        let mut events = Vec::new();
        let mut finished = false;
        loop {
            match rx.try_recv() {
                Ok(ev) => events.push(ev),
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    finished = true;
                    break;
                }
            }
        }

        let count = events.len();
        for (sections, moods) in events {
            if !moods.is_empty() {
                self.explore_moods = moods;
            }
            if !sections.is_empty() {
                self.explore_feed
                    .get_or_insert_with(Vec::new)
                    .extend(sections);
            }
        }
        // Thread still running: keep the receiver for the next frame.
        if !finished {
            self.explore_rx = Some(rx);
        }

        count
    }

    /// Drains the home feed into render state.
    fn drain_feed_events(&mut self) -> usize {
        let mut events = Vec::new();
        if let Some(rx) = self.feed_rx.as_ref() {
            while let Ok(ev) = rx.try_recv() {
                events.push(ev);
            }
        }

        let count = events.len();
        for ev in events {
            match ev {
                Ok((chips, sections)) => {
                    self.home_chips = chips;
                    self.home_feed = Some(sections);
                }
                Err(e) => {
                    eprintln!("home feed unavailable: {e}");
                }
            }
        }

        count
    }

    /// Navigates to a playlist page and fetches it (header + first shelf) in the
    /// background; covers arrive on the shared cover channel.
    pub fn open_playlist(&mut self, id: String) {
        let Some(playlist_tx) = self.playlist_tx.clone() else {
            return;
        };
        self.navigate(crate::state::Route::Playlist(id.clone()));
        self.playlist_loading = true;
        std::thread::Builder::new()
            .name("fastube-playlist".into())
            .spawn(
                move || match fastube_core::innertube::browse_playlist(&id) {
                    Ok(page) => {
                        playlist_tx.send(Ok(page)).ok();
                    }
                    Err(e) => {
                        playlist_tx.send(Err(e)).ok();
                    }
                },
            )
            .ok();
    }

    /// Drains fetched playlist pages into render state.
    fn drain_playlist_events(&mut self) -> usize {
        let mut events = Vec::new();
        if let Some(rx) = self.playlist_rx.as_ref() {
            while let Ok(ev) = rx.try_recv() {
                events.push(ev);
            }
        }

        let count = events.len();
        for ev in events {
            match ev {
                Ok(page) => {
                    self.playlist_page = Some(page);
                    self.playlist_loading = false;
                }
                Err(e) => {
                    self.playlist_loading = false;
                    self.toast(format!("Playlist failed: {e}"));
                }
            }
        }

        count
    }

    /// Signed-in library landing (playlists / albums / artists carousels).
    pub fn fetch_library(&mut self) {
        let Some(library_tx) = self.library_tx.clone() else {
            return;
        };
        self.library_failed = false;
        std::thread::Builder::new()
            .name("fastube-library".into())
            .spawn(move || {
                let sections = match fastube_core::innertube::browse_library() {
                    Ok(s) => s,
                    Err(e) => {
                        library_tx.send(Err(e)).ok();
                        return;
                    }
                };
                // Saved playlists power the sidebar list; failures keep only the carousels.
                let saved = fastube_core::innertube::browse_saved_playlists().unwrap_or_default();
                library_tx.send(Ok((sections, saved))).ok();
            })
            .ok();
    }

    /// Drains the signed-in library feed into render state.
    fn drain_library_events(&mut self) -> usize {
        let mut events = Vec::new();
        if let Some(rx) = self.library_rx.as_ref() {
            while let Ok(ev) = rx.try_recv() {
                events.push(ev);
            }
        }

        let count = events.len();
        for ev in events {
            match ev {
                Ok((sections, saved)) => {
                    self.library_feed = Some(sections);
                    self.saved_playlists = saved;
                }
                Err(e) => {
                    self.library_failed = true;
                    eprintln!("library unavailable: {e}");
                }
            }
        }

        count
    }

    /// Cover bytes from any worker thread land in the art cache, keyed by URL.
    fn drain_cover_events(&mut self) -> usize {
        let mut covers = Vec::new();
        if let Some(rx) = self.cover_rx.as_ref() {
            while let Ok(c) = rx.try_recv() {
                covers.push(c);
            }
        }
        // Which cover belongs to the playing track (stream URL or local path key).
        let current = self
            .current_stream
            .as_ref()
            .and_then(|s| s.covers.first().cloned());
        let local = self
            .audio_playlist
            .get(self.audio_idx)
            .map(|p| p.to_string_lossy().into_owned());

        let count = covers.len();
        for (url, bytes) in covers {
            self.pending_covers.remove(&url);
            self.art.store_url_bytes(&url, &bytes);
            if (Some(&url) == current.as_ref() || Some(url.clone()) == local)
                && let Some((a, b)) = crate::palette::extract_accent(&bytes)
            {
                self.apply_art_accent(a, b);
            }
        }

        count
    }

    /// Spawns the WebView2 sign-in child; its stdout cookie line lands in the vault
    /// on the worker thread and comes back as a SigninEvent.
    pub fn start_signin(&mut self) {
        self.start_signin_flow(false);
    }

    /// One flow for both sign-ins: --spotify swaps the URL, cookie name and vault target.
    pub(crate) fn start_signin_flow(&mut self, spotify: bool) {
        let Some(signin_tx) = self.signin_tx.clone() else {
            return;
        };
        let exe = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("fastube-signin.exe")));
        let Some(exe) = exe else {
            self.toast("Sign-in helper missing");
            return;
        };
        self.toast("Opening the sign-in window...");
        self.signin_is_spotify = spotify;
        let args: Vec<String> = if spotify {
            vec!["--spotify".into()]
        } else {
            Vec::new()
        };
        std::thread::Builder::new()
            .name("fastube-signin-run".into())
            .spawn(move || {
                use std::io::{BufRead, BufReader};
                use std::process::{Command, Stdio};
                let mut child = match Command::new(&exe)
                    .args(&args)
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .spawn()
                {
                    Ok(c) => c,
                    Err(e) => {
                        signin_tx.send(Err(format!("signin helper: {e}"))).ok();
                        return;
                    }
                };
                // One JSON line {"cookie": "n=v; ..."} or nothing (cancelled).
                let outcome = if let Some(stdout) = child.stdout.take() {
                    let mut reader = BufReader::new(stdout);
                    let mut line = String::new();
                    match reader.read_line(&mut line) {
                        Ok(0) | Err(_) => Ok(false),
                        Ok(_) => match serde_json::from_str::<serde_json::Value>(line.trim())
                            .ok()
                            .and_then(|v| {
                                v.get("cookie").and_then(|c| c.as_str()).map(String::from)
                            }) {
                            Some(header) => {
                                if spotify {
                                    match fastube_core::secrets::store_target(
                                        fastube_core::secrets::SPOTIFY_TARGET,
                                        &header,
                                    ) {
                                        Ok(()) => Ok(true),
                                        Err(e) => Err(e),
                                    }
                                } else {
                                    fastube_core::innertube::set_session(
                                        fastube_core::Auth::from_cookie_header(&header),
                                    );
                                    match fastube_core::secrets::store(&header) {
                                        Ok(()) => Ok(true),
                                        Err(e) => Err(e),
                                    }
                                }
                            }
                            None => Err("no cookie in helper output".to_string()),
                        },
                    }
                } else {
                    Ok(false)
                };
                let _ = child.wait();
                let _ = signin_tx.send(outcome);
            })
            .ok();
    }

    /// Starts a Spotify playlist import on a worker thread.
    pub fn start_transfer(&mut self, link: String) {
        if self.transfer_cancel.is_some() {
            self.toast("A transfer is already running");
            return;
        }
        let sp_dc = match fastube_core::secrets::load_target(fastube_core::secrets::SPOTIFY_TARGET)
        {
            Ok(Some(header)) => match fastube_core::auth::cookie_value(&header, "sp_dc") {
                Some(v) => v,
                None => {
                    self.toast("Sign in to Spotify first");
                    return;
                }
            },
            _ => {
                self.toast("Sign in to Spotify first");
                return;
            }
        };
        let events = self.transfer_tx.clone();
        let handle_tx = self.transfer_handle_tx.clone();
        self.transfer_done = None;
        self.review_items.clear();
        self.review_playlist_id = None;
        self.transfer_progress = Some((0, 0, 0, 0, 0, "Fetching playlist...".into()));
        std::thread::Builder::new()
            .name("fastube-transfer-start".into())
            .spawn(
                move || match fastube_core::spotify::fetch_playlist(&link, &sp_dc) {
                    Ok(playlist) => {
                        let handle = fastube_core::spotify::run_transfer(playlist, "", events);
                        handle_tx.send(handle).ok();
                    }
                    Err(e) => {
                        let _ = events.send(fastube_core::spotify::TransferEvent::Failed(e));
                    }
                },
            )
            .ok();
    }

    /// Start party: boots the LAN remote server and remembers the room code.
    pub fn start_party(&mut self) {
        if self.remote.is_some() {
            self.devices_open = !self.devices_open;
            return;
        }
        match fastube_remote::start() {
            Ok(handle) => {
                let code = fastube_proto::generate_room_code(
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_millis() as u64)
                        .unwrap_or(1),
                );
                self.toast(format!("Party on: {}", handle.url));
                self.party_room_code = Some(code);
                self.remote = Some(handle);
            }
            Err(e) => {
                self.party_open = false;
                self.toast(format!("Remote failed: {e}"));
            }
        }
    }

    /// Drains phone control frames + pushes snapshots at a 2 s cadence.
    fn drain_remote(&mut self) -> usize {
        if self.remote.is_none() {
            return 0;
        }
        // Drain phase holds the borrow only inside this block; actions below mutate self.
        let commands: Vec<fastube_proto::Frame> = {
            let mut drained = Vec::new();
            if let Some(handle) = self.remote.as_ref() {
                while let Ok(f) = handle.commands.try_recv() {
                    drained.push(f);
                }
            }
            drained
        };

        let count = commands.len();
        for frame in commands {
            match frame {
                fastube_proto::Frame::Play => self.audio_toggle(),
                fastube_proto::Frame::Pause => {
                    if let Some(eng) = self.audio.as_ref() {
                        eng.pause();
                    }
                }
                fastube_proto::Frame::Next => self.audio_next(),
                fastube_proto::Frame::Previous => self.audio_prev(),
                fastube_proto::Frame::Seek { position_secs } => {
                    if let Some(eng) = self.audio.as_ref() {
                        eng.seek_secs(position_secs);
                    }
                }
                fastube_proto::Frame::Volume { percent } => {
                    self.volume = percent.clamp(0, 100);
                    self.audio_push_gain();
                }
                fastube_proto::Frame::JumpQueue { index } => {
                    self.play_local_slot(index);
                }
                fastube_proto::Frame::QueueAdd { video_id, .. } => {
                    self.play_url(video_id);
                }
                fastube_proto::Frame::Ping { .. }
                | fastube_proto::Frame::Pong { .. }
                | fastube_proto::Frame::Join { .. }
                | fastube_proto::Frame::Snapshot { .. } => {}
            }
        }
        let due = self
            .remote_snapshot_last
            .map(|t| t.elapsed() >= Duration::from_secs(2))
            .unwrap_or(true);
        if due {
            let (title, artist) = self.now_playing_label();
            let (pos, dur) = self.audio_pos_dur();
            let queue = self
                .audio_playlist
                .iter()
                .map(|p| {
                    let stem = p
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    fastube_proto::QueueEntry {
                        video_id: String::new(),
                        title: stem.clone(),
                        artist: String::new(),
                    }
                })
                .collect();
            if let Some(handle) = self.remote.as_ref() {
                let members = vec!["This PC".to_string()]
                    .into_iter()
                    .chain(
                        self.party_room_code
                            .clone()
                            .into_iter()
                            .map(|_| "guest".to_string()),
                    )
                    .collect();
                let current_id = self
                    .current_stream
                    .as_ref()
                    .map(|s| s.video_id.clone())
                    .unwrap_or_default();
                let _ = handle.snapshots.send(fastube_proto::Frame::Snapshot {
                    video_id: current_id,
                    playing: self.audio_playing(),
                    position_secs: pos,
                    duration_secs: dur,
                    title,
                    artist,
                    queue,
                    members,
                });
            }
            self.remote_snapshot_last = Some(Instant::now());
        }

        count
    }

    /// Join another host's party by invite id; in-sync playback mirrors the host.
    pub fn join_party(&mut self, cx: &mut Context<Self>) {
        if self.guest.is_some() {
            self.toast("Already in a party");
            return;
        }
        let invite = self.invite_input.read(cx).value().trim().to_string();
        if invite.is_empty() {
            self.toast("Paste the invite id first");
            return;
        }
        match fastube_remote::iroh_tx::join_host(&invite, "This PC") {
            Ok(handle) => {
                self.guest = Some(handle);
                self.guest_last_video = None;
                self.toast("Joining party...");
            }
            Err(e) => self.toast(format!("Join failed: {e}")),
        }
    }

    pub fn leave_party(&mut self) {
        if let Some(handle) = self.guest.take() {
            let _ = handle.shutdown.send(());
            self.guest_last_video = None;
            self.toast("Left the party");
        }
    }

    /// Tray events: Show restores the window, Quit exits for real.
    fn drain_tray(&mut self) -> usize {
        let Some(rx) = self.tray_rx.as_ref() else {
            return 0;
        };
        let events: Vec<crate::tray::TrayEvent> = {
            let mut v = Vec::new();
            while let Ok(ev) = rx.try_recv() {
                v.push(ev);
            }
            v
        };

        let count = events.len();
        for ev in events {
            match ev {
                crate::tray::TrayEvent::Show => crate::tray::show_window(self.hwnd),
                crate::tray::TrayEvent::Quit => {
                    let _ = self.rpc_tx.take();
                    if let Some(shutdown) = self.tray_shutdown.take() {
                        let _ = shutdown.send(());
                    }
                    std::process::exit(0);
                }
            }
        }

        count
    }

    /// Track changed: push Discord presence, Last.fm now-playing, reset the scrobble
    /// clock. All fire-and-forget; integrations stay silent when unconfigured.
    pub fn track_changed(&mut self, title: &str, artist: &str, cover_url: &str, duration: f64) {
        let started = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        self.scrobble_started_at = Some(started);
        self.scrobble_meta = Some((
            artist.to_string(),
            title.to_string(),
            String::new(),
            duration,
        ));
        if let Some(rpc_tx) = self.rpc_tx.as_ref() {
            let _ = rpc_tx.send(fastube_core::rich_presence::PresenceEvent::Update(
                fastube_core::rich_presence::PresenceUpdate {
                    details: title.to_string(),
                    state: artist.to_string(),
                    cover_url: cover_url.to_string(),
                    position_secs: 0.0,
                    duration_secs: duration,
                    playing: true,
                },
            ));
        }
        // Now-playing update (best effort on its own thread).
        if let Some(creds) = self.scrobble_creds.clone()
            && let Ok(Some(session)) =
                fastube_core::secrets::load_target(fastube_core::lastfm::CRED_TARGET)
        {
            let artist = artist.to_string();
            let title = title.to_string();
            std::thread::Builder::new()
                .name("fastube-nowplaying".into())
                .spawn(move || {
                    let _ = fastube_core::lastfm::update_now_playing(
                        &creds,
                        &session,
                        &artist,
                        &title,
                        "",
                        duration.round() as u64,
                    );
                })
                .ok();
        }
    }

    /// Track finished: scrobble it (last.fm wants the START timestamp).
    pub fn scrobble_finished(&mut self) {
        let (Some(creds), Some(started), Some((artist, track, album, dur))) = (
            self.scrobble_creds.clone(),
            self.scrobble_started_at.take(),
            self.scrobble_meta.take(),
        ) else {
            return;
        };
        let Ok(Some(session)) =
            fastube_core::secrets::load_target(fastube_core::lastfm::CRED_TARGET)
        else {
            return;
        };
        std::thread::Builder::new()
            .name("fastube-scrobble".into())
            .spawn(move || {
                let _ = fastube_core::lastfm::scrobble(
                    &creds,
                    &session,
                    &artist,
                    &track,
                    &album,
                    started,
                    dur.round() as u64,
                );
            })
            .ok();
    }

    /// Guest drain: mirror host snapshots into local playback (in-sync mode).
    fn drain_guest(&mut self) -> usize {
        let Some(handle) = self.guest.as_ref() else {
            return 0;
        };
        let incoming: Vec<fastube_proto::Frame> = {
            let mut drained = Vec::new();
            while let Ok(f) = handle.incoming.try_recv() {
                drained.push(f);
            }
            drained
        };

        let count = incoming.len();
        for frame in incoming {
            match frame {
                fastube_proto::Frame::Snapshot {
                    video_id,
                    playing,
                    position_secs,
                    ..
                } => {
                    // New host track: resolve + play it locally.
                    if self.guest_last_video.as_deref() != Some(video_id.as_str())
                        && !video_id.is_empty()
                    {
                        self.guest_last_video = Some(video_id.clone());
                        self.play_url(video_id);
                    }
                    // Mirror transport deltas against the local engine.
                    if let Some(eng) = self.audio.as_ref() {
                        let local_playing = eng.playing();
                        if playing != local_playing {
                            if playing {
                                eng.play();
                            } else {
                                eng.pause();
                            }
                        }
                        let local_pos = eng.position_secs();
                        if (local_pos - position_secs).abs() > fastube_proto::RESEEK_THRESHOLD_SECS
                        {
                            eng.seek_secs(position_secs);
                        }
                    }
                }
                fastube_proto::Frame::Play => {
                    if let Some(eng) = self.audio.as_ref() {
                        eng.play();
                    }
                }
                fastube_proto::Frame::Pause => {
                    if let Some(eng) = self.audio.as_ref() {
                        eng.pause();
                    }
                }
                fastube_proto::Frame::Seek { position_secs } => {
                    if let Some(eng) = self.audio.as_ref() {
                        eng.seek_secs(position_secs);
                    }
                }
                fastube_proto::Frame::Volume { percent } => {
                    self.volume = percent.clamp(0, 100);
                    self.audio_push_gain();
                }
                _ => {}
            }
        }

        count
    }

    pub fn cancel_transfer(&mut self) {
        if let Some(handle) = self.transfer_cancel.take() {
            handle
                .cancel
                .store(true, std::sync::atomic::Ordering::Relaxed);
            self.toast("Cancelling transfer...");
        }
    }

    /// Drains transfer progress + the worker's cancel handle into render state.
    fn drain_transfer_events(&mut self) -> usize {
        let mut events = Vec::new();
        while let Ok(ev) = self.transfer_rx.try_recv() {
            events.push(ev);
        }

        let count = events.len();
        for ev in events {
            match ev {
                fastube_core::spotify::TransferEvent::Progress(i, total, m, d, n, current) => {
                    self.transfer_progress = Some((i, total, m, d, n, current));
                }
                fastube_core::spotify::TransferEvent::Doubtful {
                    track_title,
                    track_artist,
                    candidates,
                } => {
                    self.review_items.push(ReviewItem {
                        track_title,
                        track_artist,
                        candidates,
                        picked: None,
                    });
                }
                fastube_core::spotify::TransferEvent::Done(id, name) => {
                    self.transfer_done = Some(format!("{name} (id {id})"));
                    self.transfer_progress = None;
                    self.transfer_cancel = None;
                    if self.review_items.is_empty() {
                        self.toast(format!("Imported playlist: {name}"));
                    } else {
                        self.review_playlist_id = Some(id);
                        self.navigate(Route::Review);
                        self.toast(format!(
                            "{name} imported - {} tracks need a pick",
                            self.review_items.len()
                        ));
                    }
                }
                fastube_core::spotify::TransferEvent::ReviewApplied(count) => {
                    self.review_items.clear();
                    self.review_playlist_id = None;
                    if self.route() == Route::Review {
                        self.navigate(Route::Home);
                    }
                    self.toast(format!("Applied {count} picks"));
                }
                fastube_core::spotify::TransferEvent::Failed(e) => {
                    self.transfer_progress = None;
                    self.transfer_cancel = None;
                    self.toast(format!("Transfer failed: {e}"));
                }
            }
        }
        // The worker hands the cancel handle back once run_transfer has spawned.
        if self.transfer_cancel.is_none()
            && let Ok(handle) = self.transfer_handle_rx.try_recv()
        {
            self.transfer_cancel = Some(handle);
        }

        count
    }

    /// Removes the stored session everywhere.
    pub fn sign_out(&mut self) {
        fastube_core::innertube::set_session(None);
        match fastube_core::secrets::clear() {
            Ok(()) => {
                self.signed_in = false;
                self.toast("Signed out");
            }
            Err(e) => self.toast(format!("Sign out failed: {e}")),
        }
    }

    /// Lyrics lookup for the current track (skips when the key is unchanged).
    pub fn fetch_lyrics_for(
        &mut self,
        key: String,
        title: &str,
        artist: &str,
        duration: Option<f64>,
    ) {
        if self.lyrics_key.as_deref() == Some(key.as_str()) {
            return;
        }
        let Some(lyrics_tx) = self.lyrics_tx.clone() else {
            return;
        };
        self.lyrics_key = Some(key);
        self.lyrics_loading = true;
        self.lyrics = None;
        let title = title.to_string();
        let artist = artist.to_string();
        std::thread::Builder::new()
            .name("fastube-lyrics".into())
            .spawn(move || {
                let result = fastube_core::lyrics::get_lyrics(&title, &artist, "", duration);
                lyrics_tx
                    .send(match result {
                        Ok(l) => Ok(l),
                        Err(e) => Err(e),
                    })
                    .ok();
            })
            .ok();
    }

    /// Drains fetched lyrics into render state.
    fn drain_lyrics_events(&mut self) -> usize {
        let mut events = Vec::new();
        if let Some(rx) = self.lyrics_rx.as_ref() {
            while let Ok(ev) = rx.try_recv() {
                events.push(ev);
            }
        }

        let count = events.len();
        for ev in events {
            match ev {
                Ok(l) => {
                    self.lyrics = l;
                    self.lyrics_loading = false;
                }
                Err(e) => {
                    self.lyrics_loading = false;
                    eprintln!("lyrics unavailable: {e}");
                }
            }
        }

        count
    }

    /// Queue reorder keeping the playing slot pointed at the same track.
    /// Queues a download job (deduped by the manager; existing id = instant Done).
    pub fn request_download(
        &mut self,
        id: String,
        title: String,
        artist: String,
        duration: f64,
        cover: Option<String>,
    ) {
        self.request_download_quiet(id, title, artist, duration, cover, false);
    }

    pub fn request_download_quiet(
        &mut self,
        id: String,
        title: String,
        artist: String,
        duration: f64,
        cover: Option<String>,
        quiet: bool,
    ) {
        let Some(download_tx) = self.download_tx.clone() else {
            return;
        };
        if !quiet {
            self.toast(format!("Downloading: {title}"));
        }
        std::thread::Builder::new()
            .name("fastube-dl-req".into())
            .spawn(move || {
                download_tx
                    .send(DownloadJob {
                        video_id: id,
                        title,
                        artist,
                        duration_secs: duration,
                        cover_url: cover,
                    })
                    .ok();
            })
            .ok();
    }

    /// Drains manager outcomes; refreshes the cached index (Library > Downloads).
    fn drain_download_events(&mut self) -> usize {
        let mut events = Vec::new();
        if let Some(rx) = self.download_rx.as_ref() {
            while let Ok(ev) = rx.try_recv() {
                events.push(ev);
            }
        }

        let count = events.len();
        for ev in events {
            match ev {
                DownloadEvent::Done(id) => {
                    self.downloads = fastube_core::downloads::load_index();
                    self.toast(format!("Downloaded {id}"));
                }
                DownloadEvent::Failed(id, e) => {
                    self.toast(format!("Download failed ({id}): {e}"));
                }
            }
        }

        count
    }

    /// Drains the sign-in child outcome.
    fn drain_signin_events(&mut self) -> usize {
        let mut events = Vec::new();
        if let Some(rx) = self.signin_rx.as_ref() {
            while let Ok(ev) = rx.try_recv() {
                events.push(ev);
            }
        }

        let count = events.len();
        for ev in events {
            match ev {
                Ok(true) => {
                    self.signed_in = true;
                    self.toast("Signed in to YouTube");
                    // Everything user-private changes with the session: refresh it all.
                    self.fetch_library();
                    self.fetch_home_feed();
                    self.explore_feed = None;
                    self.fetch_explore();
                    self.fetch_account();
                }
                Ok(false) => {} // window closed without a session
                Err(e) => self.toast(format!("Sign in failed: {e}")),
            }
        }

        count
    }

    /// Drains search results into the state the Search route renders.
    fn drain_search_events(&mut self) -> usize {
        let mut events = Vec::new();
        if let Some(rx) = self.search_rx.as_ref() {
            while let Ok(ev) = rx.try_recv() {
                events.push(ev);
            }
        }

        let count = events.len();
        for ev in events {
            match ev {
                Ok(hits) => {
                    let count = hits.len();
                    self.search_results = Some(hits);
                    self.toast(format!("{} results", count));
                }
                Err(e) => self.toast(format!("Search failed: {e}")),
            }
        }

        count
    }

    /// Palette URL hook: resolve in the background, play when the local file is ready.
    pub fn play_url(&mut self, id: String) {
        self.play_url_named(id.clone(), id);
    }

    /// Same, with the track title for the progress toast (a raw videoId reads like an error).
    pub fn play_url_named(&mut self, id: String, title: String) {
        let Some(resolver) = self.resolver.clone() else {
            self.toast("Stream resolver unavailable");
            return;
        };
        let (Some(resolve_tx), Some(cover_tx)) = (self.resolve_tx.clone(), self.cover_tx.clone())
        else {
            return;
        };
        self.toast(format!("Resolving {title}..."));
        std::thread::Builder::new()
            .name("fastube-resolve".into())
            .spawn(move || match resolver.resolve(&id) {
                Ok(info) => {
                    if let Some(url) = info.covers.first()
                        && let Some(bytes) = fastube_core::images::fetch_cover(url)
                    {
                        cover_tx.send((url.clone(), bytes)).ok();
                    }
                    resolve_tx.send(Ok(info)).ok();
                }
                Err(e) => {
                    resolve_tx.send(Err(e)).ok();
                }
            })
            .ok();
    }

    /// Streams resolved results + fetched covers into the UI state (render-time drain).
    fn drain_resolve_events(&mut self) -> usize {
        let mut resolved = Vec::new();
        if let Some(rx) = self.resolve_rx.as_ref() {
            while let Ok(ev) = rx.try_recv() {
                resolved.push(ev);
            }
        }

        let count = resolved.len();
        for ev in resolved {
            match ev {
                Ok(info) => {
                    let hard = self.pending_hard_open;
                    self.pending_hard_open = false;
                    let msg = if let Some(eng) = self.audio.as_ref() {
                        let opened = if hard {
                            eng.open_file_immediate(Path::new(&info.stream_url))
                        } else {
                            eng.open_file(Path::new(&info.stream_url))
                        };
                        match opened {
                            Ok(()) => format!("Playing {} - {}", info.artist, info.title),
                            Err(e) => format!("Play failed: {e}"),
                        }
                    } else {
                        "Audio engine unavailable".to_string()
                    };
                    let (title, artist, duration) =
                        (info.title.clone(), info.artist.clone(), info.duration_secs);
                    self.current_stream = Some(info);
                    let (cover_url, key) = {
                        let stream = self.current_stream.as_ref();
                        (
                            stream
                                .and_then(|s| s.covers.first().cloned())
                                .unwrap_or_default(),
                            stream.map(|s| s.video_id.clone()).unwrap_or_default(),
                        )
                    };
                    self.fetch_lyrics_for(key, &title, &artist, Some(duration));
                    self.track_changed(&title, &artist, &cover_url, duration);
                    self.toast(msg);
                }
                Err(e) => self.toast(format!("Resolve failed: {e}")),
            }
        }

        count
    }

    /// Manual next: shuffle picks a random track, otherwise wraps around the queue.
    pub fn audio_next(&mut self) {
        self.pending_hard_open = true;
        let len = self.queue.len();
        if len == 0 {
            self.toast("Nothing queued yet");
            return;
        }
        let next = if self.shuffle && len > 1 {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.subsec_nanos() as usize)
                .unwrap_or(0);
            let mut candidate = nanos % len;
            if candidate == self.queue_idx {
                candidate = (candidate + 1) % len;
            }
            candidate
        } else {
            (self.queue_idx + 1) % len
        };
        self.queue_idx = next;
        self.play_current();
    }

    /// Manual previous: restart if more than 3 s in, else the previous track.
    pub fn audio_prev(&mut self) {
        self.pending_hard_open = true;
        if let Some(eng) = self.audio.as_ref()
            && eng.position_secs() > 3.0
        {
            eng.seek_secs(0.0);
            return;
        }
        let len = self.queue.len();
        if len == 0 {
            self.toast("Nothing queued yet");
            return;
        }
        self.queue_idx = (self.queue_idx + len - 1) % len;
        self.play_current();
    }

    /// TrackEnded: repeat-one replays, else the next queue entry; repeat-all wraps,
    /// autoplay tops up from the song radio, otherwise playback stops.
    pub fn audio_advance(&mut self) {
        if self.audio.is_none() {
            return;
        }
        if self.repeat_mode == RepeatMode::One && !self.queue.is_empty() {
            self.play_current();
            return;
        }
        let next = self.queue_idx + 1;
        if next < self.queue.len() {
            self.queue_idx = next;
            self.play_current();
        } else if self.repeat_mode == RepeatMode::All && !self.queue.is_empty() {
            self.queue_idx = 0;
            self.play_current();
        } else if self.autoplay {
            self.start_radio_topup();
            if let Some(eng) = self.audio.as_ref() {
                eng.pause();
            }
        } else {
            if let Some(eng) = self.audio.as_ref() {
                eng.pause();
            }
            self.toast("Queue finished");
        }
    }

    /// Cycles repeat off -> all -> one.
    pub fn cycle_repeat(&mut self) {
        self.repeat_mode = match self.repeat_mode {
            RepeatMode::Off => RepeatMode::All,
            RepeatMode::All => RepeatMode::One,
            RepeatMode::One => RepeatMode::Off,
        };
        self.toast(match self.repeat_mode {
            RepeatMode::Off => "Repeat off",
            RepeatMode::All => "Repeat all",
            RepeatMode::One => "Repeat one",
        });
    }

    /// Jump to a queue row and play it.
    pub fn queue_jump(&mut self, idx: usize) {
        if idx >= self.queue.len() {
            return;
        }
        self.pending_hard_open = true;
        self.queue_idx = idx;
        self.play_current();
    }

    /// Removes a queue row (never the playing one without skipping).
    pub fn queue_remove(&mut self, idx: usize) {
        if idx >= self.queue.len() {
            return;
        }
        let playing = idx == self.queue_idx;
        self.queue.remove(idx);
        if idx < self.queue_idx {
            self.queue_idx -= 1;
        } else if playing {
            self.queue_idx = self.queue_idx.min(self.queue.len().saturating_sub(1));
            if !self.queue.is_empty() {
                self.play_current();
            }
        }
    }

    /// Clears everything after the current track.
    pub fn queue_clear(&mut self) {
        self.queue.truncate(self.queue_idx + 1);
    }

    pub fn set_autoplay(&mut self, on: bool) {
        self.autoplay = on;
        let mut settings = fastube_core::Settings::load();
        settings.autoplay = on;
        let _ = settings.save();
        self.toast(if on {
            "Autoplay similar songs on"
        } else {
            "Autoplay similar songs off"
        });
    }

    /// Drains engine events (call each render while audio is active).
    fn drain_audio_events(&mut self) -> usize {
        let mut events = Vec::new();
        if let Some(rx) = self.audio_rx.as_ref() {
            while let Ok(ev) = rx.try_recv() {
                events.push(ev);
            }
        }

        let count = events.len();
        for ev in events {
            match ev {
                AudioEvent::TrackEnded => {
                    self.scrobble_finished();
                    self.audio_advance();
                }
                AudioEvent::AudibleEnd => {
                    if let Some(eng) = self.audio.as_ref() {
                        eng.audible_end();
                    }
                }
                AudioEvent::DecodeFailed(e) => self.toast(format!("Decode error: {e}")),
            }
        }

        count
    }

    /// Shift+Down: flip between the two pinned outputs.
    pub fn switch_output_ab(&mut self) {
        let (a, b) = (&self.device_pins[0], &self.device_pins[1]);
        let (Some(a), Some(b)) = (a, b) else {
            self.toast("Quick switch: pin two outputs (right-click them in Devices)");
            return;
        };
        let Some(eng) = self.audio.as_ref() else {
            self.toast("No audio engine available");
            return;
        };
        let next = 1 - self.active_pin;
        let name = if next == 0 { a } else { b };
        match eng.switch_device_by_name(name) {
            Ok(()) => {
                self.active_pin = next;
                self.toast(format!("Output: {name}"));
            }
            Err(e) => self.toast(format!("Switch failed: {e}")),
        }
    }

    /// OS shell transport buttons (volume flyout / media overlays).
    fn drain_smtc_buttons(&mut self) -> usize {
        let mut btns = Vec::new();
        if let Some(rx) = self.smtc_btns.as_ref() {
            while let Ok(b) = rx.try_recv() {
                btns.push(b);
            }
        }
        let mut advance = false;

        let count = btns.len();
        for b in btns {
            match b {
                SmtcButton::Play => {
                    if let Some(eng) = self.audio.as_ref() {
                        eng.play();
                    }
                }
                SmtcButton::Pause => {
                    if let Some(eng) = self.audio.as_ref() {
                        eng.pause();
                    }
                }
                SmtcButton::Next => advance = true,
                SmtcButton::Previous => {
                    if let Some(eng) = self.audio.as_ref() {
                        eng.seek_secs(0.0);
                    }
                }
            }
        }
        if advance {
            self.audio_advance();
        }

        count
    }

    /// Metadata on track change, status on change, timeline at most every 5 s.
    fn push_smtc_state(&mut self) {
        let Some(eng) = self.audio.as_ref() else {
            return;
        };
        let (pos, dur) = (eng.position_secs(), eng.duration_secs());
        let playing = eng.playing();
        let track_changed = self.smtc_meta_track != self.audio_idx;
        let title = self
            .audio_playlist
            .get(self.audio_idx)
            .map(|p| track_label(p.as_path()))
            .unwrap_or_default();

        if track_changed {
            eng.smtc_metadata(&title, "");
            self.smtc_meta_track = self.audio_idx;
        }
        if playing != self.smtc_last_playing {
            eng.smtc_playing(playing);
            self.smtc_last_playing = playing;
        }
        let timeline_due = self
            .smtc_timeline_last
            .map(|t| t.elapsed() >= Duration::from_secs(5))
            .unwrap_or(true);
        if timeline_due && playing {
            eng.smtc_timeline(pos, dur);
            self.smtc_timeline_last = Some(Instant::now());
        }
    }

    /// Pins or unpins a device into slot A (index 0) or B (index 1).
    /// Right-click menu target: pin/clear a specific A or B slot.
    pub fn pin_output(&mut self, name: String, slot: usize, clear: bool) {
        if clear {
            self.device_pins[slot] = None;
            self.toast(if slot == 0 {
                "Unpinned A"
            } else {
                "Unpinned B"
            });
            return;
        }
        self.device_pins[slot] = Some(name.clone());
        self.toast(format!(
            "Quick switch {}: {name}",
            if slot == 0 { "A" } else { "B" }
        ));
    }

    pub fn set_transition(&mut self, t: fastube_audio::Transition) {
        if let Some(eng) = self.audio.as_ref() {
            eng.set_transition(t);
        }
        self.transition = t;
    }

    pub fn route(&self) -> Route {
        self.history[self.hist_pos].clone()
    }

    pub fn navigate(&mut self, route: Route) {
        // Library content is user-private: fetch once a session exists, on first visit.
        if route == Route::Library
            && (self.library_feed.is_none() || self.library_failed)
            && self.signed_in
        {
            self.fetch_library();
        }
        if route == Route::Explore {
            self.fetch_explore();
        }
        history_push(&mut self.history, &mut self.hist_pos, route);
    }

    pub fn theme(&self) -> Theme {
        let (a, b) = self.accent_rgb();
        Theme {
            mode: self.mode,
            accent_a_rgb: a,
            accent_b_rgb: b,
        }
    }

    /// Current accent colors, interpolated during a crossfade. The art-derived pair
    /// overrides the named accent while a track plays.
    pub fn accent_rgb(&self) -> (u32, u32) {
        let (a, b) = self.art_accent.unwrap_or_else(|| self.accent.pair_rgb());
        match self.accent_anim {
            Some((start, fa, fb)) => {
                let t = (start.elapsed().as_secs_f64() / 0.45).clamp(0., 1.) as f32;
                (mix_u32(fa, a, t), mix_u32(fb, b, t))
            }
            None => (a, b),
        }
    }

    /// Crossfade to the playing cover's extracted pair.
    pub fn apply_art_accent(&mut self, a: u32, b: u32) {
        if self.art_accent == Some((a, b)) {
            return;
        }
        let (fa, fb) = self.accent_rgb();
        self.accent_anim = Some((Instant::now(), fa, fb));
        self.art_accent = Some((a, b));
    }

    pub fn set_accent(&mut self, accent: Accent) {
        let (fa, fb) = self.accent_rgb();
        self.accent_anim = Some((Instant::now(), fa, fb));
        self.accent = accent;
    }

    pub fn cycle_accent(&mut self) {
        self.art_accent = None;
        self.set_accent(self.accent.next());
        self.toast(format!("Accent: {}", self.accent.name()));
    }

    pub fn set_mode(&mut self, mode: ThemeMode, cx: &mut App) {
        self.mode = mode;
        // gpui-component paints inputs/pickers from its own global theme - keep both in sync.
        crate::theme::sync_kit(mode, cx);
        self.toast(match mode {
            ThemeMode::Dark => "Dark theme",
            ThemeMode::Light => "Light theme",
        });
    }

    pub fn accent_settled(&self) -> bool {
        match self.accent_anim {
            Some((start, _, _)) => start.elapsed().as_secs_f64() >= 0.45,
            None => true,
        }
    }

    pub fn toast(&mut self, text: impl Into<String>) {
        self.toasts.push(Toast {
            text: text.into(),
            at: Instant::now(),
        });
        if self.toasts.len() > 3 {
            self.toasts.remove(0);
        }
    }

    pub fn toast_alive(&self) -> bool {
        self.toasts
            .iter()
            .any(|t| t.at.elapsed().as_secs_f64() < 2.4)
    }

    /// Queues one cover for the lazy fetcher (deduped; capped so idle pages stay cheap).
    fn request_cover(&mut self, url: &str) {
        if url.is_empty()
            || self.pending_covers.contains(url)
            || self.pending_covers.len() >= 48
            || self.art.get_by_key(url).is_some()
        {
            return;
        }
        let Some(cover_tx) = self.cover_tx.clone() else {
            return;
        };
        self.pending_covers.insert(url.to_string());
        let url_owned = url.to_string();
        std::thread::Builder::new()
            .name("fastube-cover".into())
            .spawn(move || {
                if let Some(bytes) = fastube_core::images::fetch_cover(&url_owned) {
                    cover_tx.send((url_owned, bytes)).ok();
                }
            })
            .ok();
    }

    /// Loads covers for everything the current pages render, replacing the old
    /// fixed per-response budget: tiles get art as soon as it lands.
    fn prefetch_page_covers(&mut self) {
        let mut urls: Vec<String> = Vec::new();
        if let Some(feed) = self.home_feed.as_ref() {
            for section in feed {
                for meta in &section.items {
                    urls.extend(meta.cover_url.clone());
                }
            }
        }
        if let Some(sections) = self.explore_feed.as_ref() {
            for section in sections {
                for meta in &section.items {
                    urls.extend(meta.cover_url.clone());
                }
            }
        }
        if let Some(results) = self.search_results.as_ref() {
            for (meta, _) in results {
                urls.extend(meta.cover_url.clone());
            }
        }
        if let Some(page) = self.playlist_page.as_ref() {
            urls.extend(page.cover.clone());
            for meta in &page.tracks {
                urls.extend(meta.cover_url.clone());
            }
        }
        if let Some(sections) = self.library_feed.as_ref() {
            for section in sections {
                for meta in &section.items {
                    urls.extend(meta.cover_url.clone());
                }
            }
        }
        for meta in &self.saved_playlists {
            urls.extend(meta.cover_url.clone());
        }
        urls.truncate(120);
        for url in urls {
            self.request_cover(&url);
        }
    }

    // ---------- queue model (Phase 4) ----------

    /// Replaces the queue and starts playing `start`.
    pub fn play_queue(&mut self, tracks: Vec<QueueTrack>, start: usize, source: String) {
        if tracks.is_empty() {
            self.toast("Nothing to play");
            return;
        }
        self.queue = tracks;
        self.queue_idx = start.min(self.queue.len() - 1);
        self.queue_source = source;
        self.play_current();
    }

    /// Plays a single song with radio-style autoplay after it (song cards, search).
    pub fn play_from_meta(&mut self, meta: &fastube_core::TrackMeta) {
        // A song row (mixes carry both a videoId and a mix playlistId) always plays its
        // song; only true collections (no videoId) open their page instead.
        if meta.id.is_empty() && meta.playlist_id.is_some() {
            if let Some(pid) = meta.playlist_id.clone() {
                self.open_playlist(pid);
            }
            return;
        }
        self.play_queue(vec![QueueTrack::from_meta(meta)], 0, "Radio".to_string());
    }

    /// Plays the playlist rows from `start` (row click / Play button).
    pub fn play_queue_from_metas(
        &mut self,
        metas: Vec<fastube_core::TrackMeta>,
        start: usize,
        source: String,
    ) {
        self.play_queue(queue_from_metas(&metas), start, source);
    }

    /// Plays whatever sits at queue_idx now (stream resolves async, local opens sync).
    fn play_current(&mut self) {
        let Some(track) = self.queue.get(self.queue_idx).cloned() else {
            return;
        };
        if let Some(path) = track.id.strip_prefix("file:") {
            let pos = self
                .audio_playlist
                .iter()
                .position(|p| p.to_string_lossy() == path);
            if let Some(pos) = pos {
                self.audio_idx = pos;
                let hard = self.pending_hard_open;
                self.pending_hard_open = false;
                self.open_slot(
                    pos,
                    if hard {
                        OpenStyle::Immediate
                    } else {
                        OpenStyle::Fading
                    },
                );
            } else {
                self.toast("Local file missing from the playlist");
            }
            return;
        }
        if track.id.is_empty() {
            return;
        }
        self.play_url_named(track.id.clone(), track.title.clone());
    }

    /// Local --file lists seed the queue once (titles + cover keys per file).
    fn seed_local_queue(&mut self) {
        if !self.queue.is_empty() || self.audio_playlist.is_empty() {
            return;
        }
        self.queue = self
            .audio_playlist
            .iter()
            .map(|p| QueueTrack::from_file(p))
            .collect();
        self.queue_idx = self.audio_idx;
        self.queue_source = "Local files".to_string();
    }

    /// Autoplay top-up: when the queue is done, extend it with the song radio.
    fn start_radio_topup(&mut self) {
        let Some(last) = self.queue.last() else {
            return;
        };
        if last.id.is_empty() || last.id.starts_with("file:") {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        self.radio_rx = Some(rx);
        self.radio_pending_play = true;
        let id = last.id.clone();
        std::thread::Builder::new()
            .name("fastube-radio".into())
            .spawn(move || {
                let out = match fastube_core::innertube::radio_queue(&id, None) {
                    Ok((rows, _)) => queue_from_metas(&rows),
                    Err(_) => Vec::new(),
                };
                tx.send(out).ok();
            })
            .ok();
    }

    fn drain_radio_events(&mut self) -> usize {
        let mut events = Vec::new();
        if let Some(rx) = self.radio_rx.as_ref() {
            while let Ok(ev) = rx.try_recv() {
                events.push(ev);
            }
        }

        let count = events.len();
        for rows in events {
            self.radio_rx = None;
            if rows.is_empty() {
                self.radio_pending_play = false;
                continue;
            }
            let was_at_end = self.queue_idx + 1 >= self.queue.len();
            let start = self.queue.len();
            self.queue.extend(rows);
            if self.radio_pending_play && was_at_end {
                self.queue_idx = start;
                self.play_current();
            }
            self.radio_pending_play = false;
        }

        count
    }

    /// Opens a transient context menu at the click position (absolute overlay).
    pub fn open_menu(&mut self, x: f32, y: f32, items: Vec<MenuItem>) {
        if items.is_empty() {
            return;
        }
        self.menu = Some(MenuState { x, y, items });
    }

    pub fn close_menu(&mut self) {
        self.menu = None;
    }

    /// Runs one context-menu action (menus store plain data, actions live here).
    pub fn run_menu_action(&mut self, action: MenuAction, cx: &mut Context<Self>) {
        match action {
            MenuAction::PlayNext(track) => {
                let at = (self.queue_idx + 1).min(self.queue.len());
                self.queue.insert(at, track);
                self.toast("Playing next");
            }
            MenuAction::Append(track) => {
                self.queue.push(track);
                self.toast("Added to queue");
            }
            MenuAction::AppendAll(tracks) => {
                let n = tracks.len();
                self.queue.extend(tracks);
                self.toast(format!("Added {n} to the queue"));
            }
            MenuAction::Download(tracks) => {
                let n = tracks.len();
                for t in tracks {
                    self.request_download_quiet(
                        t.id,
                        t.title,
                        t.artist,
                        t.duration_secs.unwrap_or(0.0),
                        t.cover_url,
                        n > 1,
                    );
                }
                if n > 1 {
                    self.toast(format!("Downloading {n} tracks"));
                }
            }
            MenuAction::CopyText(text) => {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                self.toast("Link copied");
            }
            MenuAction::PinOutput { name, slot, clear } => {
                self.pin_output(name, slot, clear);
            }
            MenuAction::PickOption { slot, value } => {
                match slot {
                    0 => {
                        let mut settings = fastube_core::Settings::load();
                        settings.start_page = value.clone();
                        let _ = settings.save();
                        self.toast(format!("Start page: {value} (applies after a restart)"));
                    }
                    // Sound tab: the output-device dropdown (slot mirrors the only
                    // consumer; devices need a live engine switch, not a saved string).
                    1 => {
                        let Some(eng) = self.audio.as_ref() else {
                            self.toast("No audio engine");
                            return;
                        };
                        match eng.switch_device_by_name(&value) {
                            Ok(()) => self.toast(format!("Output: {value}")),
                            Err(e) => self.toast(format!("Switch failed: {e}")),
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    /// Fetches the Google account name + avatar for the corner cluster.
    pub fn fetch_account(&mut self) {
        let (tx, rx) = std::sync::mpsc::channel();
        self.account_rx = Some(rx);
        std::thread::Builder::new()
            .name("fastube-account".into())
            .spawn(move || {
                tx.send(fastube_core::innertube::account_info()).ok();
            })
            .ok();
    }

    fn drain_account_events(&mut self) -> usize {
        let mut events = Vec::new();
        if let Some(rx) = self.account_rx.as_ref() {
            while let Ok(ev) = rx.try_recv() {
                events.push(ev);
            }
        }

        let count = events.len();
        for ev in events {
            match ev {
                Ok((name, photo)) => {
                    self.account_name = name;
                    if let Some(url) = photo {
                        self.request_cover(&url);
                        self.account_photo = Some(url);
                    }
                }
                Err(e) => {
                    eprintln!("account info unavailable: {e}");
                }
            }
        }

        count
    }

    /// Drains every worker channel; returns how many events were processed. Used by
    /// both the render path and the wake loop.
    pub fn drain_all(&mut self) -> usize {
        let mut n = self.drain_search_events();
        n += self.drain_feed_events();
        n += self.drain_explore_events();
        n += self.drain_playlist_events();
        n += self.drain_cover_events();
        n += self.drain_signin_events();
        n += self.drain_library_events();
        n += self.drain_lyrics_events();
        n += self.drain_download_events();
        n += self.drain_transfer_events();
        n += self.drain_remote();
        n += self.drain_guest();
        n += self.drain_tray();
        n += self.drain_account_events();
        n += self.drain_radio_events();
        if self.audio_active() {
            n += self.drain_audio_events();
            n += self.drain_resolve_events();
            n += self.drain_smtc_buttons();
            self.push_smtc_state();
        }
        n
    }

    /// Background results must render without any input: a 200ms tick invalidates the
    /// view; the render pass drains the worker channels. Draining inside an async entity
    /// update panics when an input dispatch already holds the entity borrow (RefCell
    /// already borrowed, seen in the wild at the 200ms tick), so this tick only calls
    /// App::notify, which never touches the entity.
    pub fn arm_wake(&mut self, cx: &mut Context<Self>) {
        let id = cx.entity_id();
        cx.spawn(async move |_this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(200))
                    .await;
                // AsyncApp::update runs the closure on the App context (no entity
                // borrow involved), so this cannot collide with a render.
                cx.update(|cx| cx.notify(id));
            }
        })
        .detach();
    }

    pub fn run_cmd(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Nav(route) => {
                self.palette_open = false;
                self.navigate(route);
            }
            Cmd::ThemeToggle => {
                self.palette_open = false;
                self.settings_open = true;
                self.settings_tab = 2;
            }
            Cmd::AccentCycle => self.cycle_accent(),
            Cmd::Devices => {
                self.palette_open = false;
                self.devices_open = !self.devices_open;
            }
            Cmd::PlayUrl(id) => {
                self.palette_open = false;
                self.play_url(id);
            }
            Cmd::Search(query) => {
                self.palette_open = false;
                self.search_youtube(query);
            }
            Cmd::OpenPlaylist(id) => {
                self.palette_open = false;
                self.open_playlist(id);
            }
            Cmd::SettingsTab(i) => {
                self.palette_open = false;
                self.settings_open = true;
                self.settings_tab = i;
            }
            Cmd::ToggleLyrics => {
                self.palette_open = false;
                self.lyrics_lit = !self.lyrics_lit;
                if self.lyrics_lit {
                    self.queue_lit = false;
                }
            }
            Cmd::ToggleQueue => {
                self.palette_open = false;
                self.queue_lit = !self.queue_lit;
                let mut settings = fastube_core::Settings::load();
                settings.queue_open = self.queue_lit;
                let _ = settings.save();
                if self.queue_lit {
                    self.lyrics_lit = false;
                }
            }
            Cmd::ToggleFullscreen => {
                self.palette_open = false;
                self.fullscreen = !self.fullscreen;
                if !self.fullscreen {
                    self.fs_queue = false;
                }
            }
            Cmd::DownloadCurrent => {
                self.palette_open = false;
                let job = self.current_stream.as_ref().map(|s| {
                    (
                        s.video_id.clone(),
                        s.title.clone(),
                        s.artist.clone(),
                        s.duration_secs,
                        s.covers.first().cloned(),
                    )
                });
                match job {
                    Some((id, title, artist, dur, cover)) => {
                        self.request_download(id, title, artist, dur, cover)
                    }
                    None => self.toast("Nothing playing to download"),
                }
            }
            Cmd::SignOut => {
                self.palette_open = false;
                self.sign_out();
            }
        }
    }
}

fn mix_u32(from: u32, to: u32, t: f32) -> u32 {
    let a = [
        ((from >> 16) & 0xFF) as f32,
        ((from >> 8) & 0xFF) as f32,
        (from & 0xFF) as f32,
    ];
    let b = [
        ((to >> 16) & 0xFF) as f32,
        ((to >> 8) & 0xFF) as f32,
        (to & 0xFF) as f32,
    ];
    let ch = |i: usize| (a[i] + (b[i] - a[i]) * t.clamp(0., 1.)).round() as u32;
    (ch(0) << 16) | (ch(1) << 8) | ch(2)
}

fn track_label(path: &std::path::Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

impl Render for AppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Draining here is the safe side of arm_wake: this borrow is legitimate (we ARE
        // the render), and results land in state before elements read them.
        self.drain_all();
        let t = self.theme();

        // Top-bar search: Enter runs a YouTube Music search (same as the palette).
        if self.search_sub.is_none() {
            self.search_sub = Some(cx.subscribe(&self.search, |this, _, event, cx| {
                if matches!(
                    event,
                    gpui_kit::component::input::InputEvent::PressEnter { .. }
                ) {
                    let query = this.search.read(cx).value().trim().to_string();
                    if !query.is_empty() {
                        this.search_youtube(query);
                    }
                    cx.notify();
                }
            }));
        }
        // Volume typed straight into the player bar (Enter applies).
        if self.volume_sub.is_none() {
            self.volume_sub = Some(cx.subscribe(&self.volume_input, |this, _, event, cx| {
                if matches!(
                    event,
                    gpui_kit::component::input::InputEvent::PressEnter { .. }
                ) {
                    let text = this.volume_input.read(cx).value().trim().to_string();
                    let cleaned = text.trim_end_matches('%').to_string();
                    if let Ok(v) = cleaned.parse::<i32>() {
                        this.volume = v.clamp(0, 100);
                        this.audio_push_gain();
                    }
                    cx.notify();
                }
            }));
        }

        // Restored session: fetch the account name + photo once (sign-in path refetches).
        // Library too, or the sidebar playlist list stays empty until Library is visited.
        if self.signed_in && self.account_photo.is_none() && self.account_rx.is_none() {
            self.fetch_account();
        }
        if self.signed_in && self.library_feed.is_none() && self.library_rx.is_none() {
            self.fetch_library();
        }
        self.seed_local_queue();
        self.prefetch_page_covers();

        if self.fullscreen {
            // Catalog channels still drain while fullscreen (covers/lyrics arrive live).
            self.drain_search_events();
            self.drain_feed_events();
            self.drain_explore_events();
            self.drain_playlist_events();
            self.drain_cover_events();
            self.drain_signin_events();
            self.drain_library_events();
            self.drain_lyrics_events();
            self.drain_download_events();
            self.drain_transfer_events();
            if self.remote.is_some() {
                self.drain_remote();
            }
            if self.guest.is_some() {
                self.drain_guest();
            }
            self.drain_tray();
            if self.audio_active() {
                self.drain_audio_events();
                self.drain_resolve_events();
                self.drain_smtc_buttons();
                self.push_smtc_state();
            }
            let mut hotkey_fires = 0u32;
            if let Some(rx) = self.hotkey_rx.as_ref() {
                while rx.try_recv().is_ok() {
                    hotkey_fires += 1;
                }
            }
            for _ in 0..hotkey_fires {
                self.switch_output_ab();
            }
            return self.fullscreen_view(window, cx).into_any_element();
        }

        let root = div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .font_family("Inter")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
                let Some(slot) = this.rebinding else {
                    return;
                };
                let ks = &event.keystroke;
                let key = ks.key.as_str();
                if key == "escape" {
                    this.rebinding = None;
                    this.toast("Rebind cancelled");
                    cx.notify();
                    return;
                }
                let mut combo = String::new();
                if ks.modifiers.control {
                    combo.push_str("ctrl-");
                }
                if ks.modifiers.alt {
                    combo.push_str("alt-");
                }
                if ks.modifiers.shift && key != "shift" {
                    combo.push_str("shift-");
                }
                combo.push_str(key);
                let slot_name = match slot {
                    1 => {
                        let mut s = fastube_core::Settings::load();
                        s.bind_fullscreen = combo.clone();
                        let _ = s.save();
                        "Fullscreen"
                    }
                    2 => {
                        let mut s = fastube_core::Settings::load();
                        s.bind_queue = combo.clone();
                        let _ = s.save();
                        "Queue column"
                    }
                    // Slot 3 (global A/B hotkey) stays fixed: the global-hotkey manager
                    // is registered once per process and intentionally leaked.
                    3 => "Output A/B flip",
                    _ => "Shortcut",
                };
                this.rebinding = None;
                this.apply_key_binds(cx);
                this.toast(format!("{slot_name}: {combo}"));
                cx.notify();
            }))
            .bg(t.bg())
            .text_color(t.fg())
            .on_action(cx.listener(|this, _: &OpenPalette, _, cx| {
                this.palette_open = true;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &CloseOverlay, _, cx| {
                if this.menu.is_some() {
                    this.close_menu();
                } else if this.palette_open {
                    this.palette_open = false;
                } else if this.settings_open {
                    this.settings_open = false;
                } else if this.devices_open {
                    this.devices_open = false;
                } else if this.fullscreen {
                    this.fullscreen = false;
                    this.fs_queue = false;
                    window.toggle_fullscreen();
                }
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleFullscreen, window, cx| {
                this.fullscreen = !this.fullscreen;
                if !this.fullscreen {
                    this.fs_queue = false;
                }
                window.toggle_fullscreen();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleFsQueue, _, cx| {
                if this.fullscreen {
                    this.fs_queue = !this.fs_queue;
                }
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &SwitchOutputAB, _, cx| {
                this.switch_output_ab();
                cx.notify();
            }))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_row()
                    .child(self.sidebar(cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .flex()
                            .flex_col()
                            .bg(linear_gradient(
                                180.,
                                linear_color_stop(t.accent_a(), 0.),
                                linear_color_stop(t.home_end(), 1.),
                            ))
                            .child(self.top_bar(window, cx))
                            .child(
                                div()
                                    .id("pagescroll")
                                    .flex_1()
                                    .min_h_0()
                                    .overflow_y_scroll()
                                    .child(self.page(window, cx)),
                            ),
                    ),
            )
            .child(self.player_bar(window, cx))
            .when(self.devices_open && !self.settings_open, |s| {
                s.child(self.devices_popup(window, cx))
            })
            .when(self.settings_open, |s| {
                s.child(self.settings_modal(window, cx))
            })
            .when(self.palette_open, |s| {
                s.child(self.palette_overlay(window, cx))
            })
            .when(self.menu.is_some(), |s| {
                s.child(self.menu_overlay(window, cx))
            })
            .when(self.lyrics_lit, |s| s.child(self.lyrics_panel(window, cx)))
            .when(self.queue_lit, |s| s.child(self.queue_panel(window, cx)))
            .child(self.toasts());

        // Catalog channels drain regardless of the audio engine (feed/search/playlist work
        // without --file); engine-only channels stay under the audio gate.
        self.drain_search_events();
        self.drain_feed_events();
        self.drain_playlist_events();
        self.drain_cover_events();
        self.drain_signin_events();
        self.drain_library_events();
        self.drain_lyrics_events();
        self.drain_download_events();
        self.drain_transfer_events();
        if self.remote.is_some() {
            self.drain_remote();
        }
        if self.guest.is_some() {
            self.drain_guest();
        }
        self.drain_tray();
        if self.audio_active() {
            self.drain_audio_events();
            self.drain_resolve_events();
            self.drain_smtc_buttons();
            self.push_smtc_state();
        }
        // Global Shift+Down (works while the app is unfocused too).
        let mut hotkey_fires = 0u32;
        if let Some(rx) = self.hotkey_rx.as_ref() {
            while rx.try_recv().is_ok() {
                hotkey_fires += 1;
            }
        }
        for _ in 0..hotkey_fires {
            self.switch_output_ab();
        }
        if self.clock.playing()
            || self.audio_playing()
            || !self.accent_settled()
            || self.toast_alive()
        {
            window.request_animation_frame();
        }

        root.into_any_element()
    }
}

/// Bindings from the user's saved keys (Settings > Keyboard shortcuts). The fixed rows
/// (Ctrl+K, Escape) never move; media keys go through SMTC, not the keymap.
pub fn key_bindings() -> Vec<KeyBinding> {
    let cfg = fastube_core::Settings::load();
    // KeyBinding::new wants 'static; each rebind leaks ~3 short strings, fine for a
    // user-initiated action that happens a handful of times ever.
    let ab: &'static str = Box::leak(cfg.bind_ab.into_boxed_str());
    let fs: &'static str = Box::leak(cfg.bind_fullscreen.into_boxed_str());
    let q: &'static str = Box::leak(cfg.bind_queue.into_boxed_str());
    vec![
        KeyBinding::new("ctrl-k", OpenPalette, None),
        KeyBinding::new("escape", CloseOverlay, None),
        KeyBinding::new(ab, SwitchOutputAB, None),
        KeyBinding::new(fs, ToggleFullscreen, None),
        KeyBinding::new(q, ToggleFsQueue, None),
    ]
}

impl AppView {
    /// Re-applies the saved key map after a rebind: keymap swaps wholesale.
    pub fn apply_key_binds(&mut self, cx: &mut Context<Self>) {
        let binds = key_bindings();
        cx.clear_key_bindings();
        cx.bind_keys(binds);
    }
}

pub const WINDOW_MIN: (f32, f32) = (720., 520.);
pub const WINDOW_START: (f32, f32) = (1180., 780.);
