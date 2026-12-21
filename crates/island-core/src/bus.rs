use crate::state::{
    AgentSession, AudioState, BatteryState, BrightnessState, ClipEntry, MediaState,
    PendingPermission, PrivacyState,
};

#[derive(Debug, Clone)]
pub enum IslandEvent {
    LookupResult(u64,Option<crate::conversion::Answer>),
    Weather(Option<(i16, u8)>),
    Meeting { title: String, starts: String, url: Option<String> },
    MediaUpdated(MediaState),
    SpectrumUpdated([f32; 24]),
    MasterAudioUpdated { volume: f32, muted: bool, feedback: bool },
    AudioSessionsUpdated(AudioState),
    OutputsUpdated(Vec<crate::audio_output::AudioOutput>),
    MicUpdated { muted: Option<bool>, feedback: bool },
    OutputSwitched(Result<String, ()>),
    PrivacyUpdated(PrivacyState),
    BatteryUpdated(BatteryState),
    BrightnessUpdated(u64, BrightnessState),
    ClipboardUpdated(Vec<ClipEntry>),
    ClipboardWritten(bool),
    ImageExported(Result<std::path::PathBuf, ()>),
    ShelfArchiveFinished(Result<std::path::PathBuf, ()>),
    StartupChanged(Result<bool, ()>),
    OcrCompleted(String),
    Toast { title: String, body: String },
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
    SetMasterVolume(f32),
    ToggleMasterMute,
    ToggleMic,
    SetMicMuted(bool),
    SetAppVolume { pid: u32, volume: f32 },
    SetBrightness(u64, u8),
    CopyText(String),
    CopyImage(std::sync::Arc<crate::ClipImage>),
    CopyPhoto(std::sync::Arc<crate::booth::Frame>),
    CopyFiles(Vec<String>),
    ExportImage(String, crate::shelf::ImageAction),
    ZipShelfFiles(Vec<String>),
    RunOcrRect { x: i32, y: i32, w: i32, h: i32 },
    SetStartup(bool),
    AnswerPermission { request_id: String, allow: bool },
}
