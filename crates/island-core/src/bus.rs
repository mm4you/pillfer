use crate::state::{
    AgentSession, AudioState, BatteryState, BrightnessState, ClipEntry, MediaState,
    PendingPermission, PrivacyState,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OcrOutcome {
    Empty,
    Copied(usize),
    CopyFailed,
    ScanFailed,
}

#[derive(Debug, Clone)]
pub enum IslandEvent {
    LookupResult(u64,Option<crate::conversion::Answer>),
    Weather(Option<(i16, u8)>),
    Meeting { title: String, starts: String, url: Option<String> },
    MediaUpdated(MediaState),
    SpectrumUpdated([f32; 24]),
    // Nonzero route identifies a continuous binding to one default device.
    // A reconnect receives a new route even when Windows reuses the ID.
    MasterAudioUpdated { route: u64, volume: f32, muted: bool, feedback: bool },
    AudioSessionsUpdated(u64, AudioState),
    OutputsUpdated(Vec<crate::audio_output::AudioOutput>),
    MicUpdated { muted: Option<bool>, feedback: bool },
    OutputSwitched(Result<String, ()>),
    PrivacyUpdated(PrivacyState),
    BatteryUpdated(BatteryState),
    BrightnessUpdated(u64, u64, BrightnessState),
    ClipboardUpdated(Vec<ClipEntry>),
    ClipboardWritten(bool),
    ImageExported(Result<std::path::PathBuf, ()>),
    ShelfArchiveFinished(Result<std::path::PathBuf, ()>),
    StartupChanged(Result<bool, ()>),
    OcrCompleted(OcrOutcome),
    AgentCompleted { kind: crate::AgentKind, workspace: String },
    AgentsUpdated(Vec<AgentSession>),
    PermissionRequested(PendingPermission),
    PermissionCleared(String),
}

/// The most demanding consumer currently visible on the overlay.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProviderActivity {
    Parked,
    #[default]
    Idle,
    Active,
    Spectrum,
    Mixer,
}

#[derive(Debug, Clone)]
pub enum IslandCommand {
    Lookup(u64,crate::conversion::Lookup),
    SetActivity(ProviderActivity),
    MediaToggle,
    MediaNext,
    MediaPrev,
    MediaSeekMs(i64),
    SetAudioOutput(String),
    SetMasterVolume { route: u64, volume: f32 },
    ReadMasterVolume { route: u64 },
    ToggleMasterMute { route: u64 },
    ToggleMic,
    SetMicMuted(bool),
    SetAppMute { route: u64, pid: u32, muted: bool },
    SetAppVolume { route: u64, pid: u32, volume: f32 },
    RefreshBrightness(u64, BrightnessDisplay),
    SetBrightness(u64, u8),
    CopyText(String),
    CopyImage(std::sync::Arc<crate::ClipImage>),
    CopyPhoto(crate::booth::PhotoCopy, std::sync::mpsc::SyncSender<crate::booth::FileAction>),
    CopyFiles(Vec<String>),
    ExportImage(String, crate::shelf::ImageAction),
    ZipShelfFiles(Vec<String>),
    RunOcrRect { x: i32, y: i32, w: i32, h: i32 },
    SetStartup(bool),
    AnswerPermission { request_id: String, allow: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrightnessDisplay {
    pub handle: isize,
    pub name: String,
    pub only_display: bool,
}
