use crate::state::{
    AgentSession, AudioState, BatteryState, BrightnessState, ClipEntry, MediaState,
    PendingPermission, PrivacyState,
};

#[derive(Debug, Clone)]
pub enum IslandEvent {
    MediaUpdated(MediaState),
    SpectrumUpdated([f32; 24]),
    MasterAudioUpdated { volume: f32, muted: bool },
    AudioSessionsUpdated(AudioState),
    PrivacyUpdated(PrivacyState),
    BatteryUpdated(BatteryState),
    BrightnessUpdated(BrightnessState),
    ClipboardUpdated(Vec<ClipEntry>),
    OcrCompleted(String),
    Toast { title: String, body: String },
    AgentsUpdated(Vec<AgentSession>),
    PermissionRequested(PendingPermission),
    PermissionCleared(String),
}

#[derive(Debug, Clone)]
pub enum IslandCommand {
    MediaToggle,
    MediaNext,
    MediaPrev,
    MediaSeekMs(i64),
    SetMasterVolume(f32),
    ToggleMasterMute,
    SetAppVolume { pid: u32, volume: f32 },
    SetBrightness(u8),
    CopyText(String),
    CopyFiles(Vec<String>),
    RunOcrRect { x: i32, y: i32, w: i32, h: i32 },
    SetStartup(bool),
    AnswerPermission { request_id: String, allow: bool },
}
