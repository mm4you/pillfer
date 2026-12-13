use crate::state::{AgentSession, AudioState, BatteryState, MediaState, PendingPermission, PrivacyState};

#[derive(Debug, Clone)]
pub enum IslandEvent {
    MediaUpdated(MediaState),
    SpectrumUpdated([f32; 24]),
    MasterAudioUpdated { volume: f32, muted: bool },
    AudioSessionsUpdated(AudioState),
    PrivacyUpdated(PrivacyState),
    BatteryUpdated(BatteryState),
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
    AnswerPermission { request_id: String, allow: bool },
}
