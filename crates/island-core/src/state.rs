use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IslandMode {
    Idle,
    Compact,
    Expanded,
    Parked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExpandedTab {
    Media,
    AudioMixer,
    Agents,
    System,
}

#[derive(Debug, Clone)]
pub struct LyricLine {
    pub time_ms: i64,
    pub text: String,
}

#[derive(Debug, Clone, Default)]
pub struct MediaState {
    pub active: bool,
    pub playing: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub source_app: String,
    pub position_ms: i64,
    pub duration_ms: i64,
    pub last_updated: Option<Instant>,
    pub artwork_rgba: Option<Vec<u8>>,
    pub artwork_w: u32,
    pub artwork_h: u32,
    pub artwork_rev: u64,
    pub accent_rgb: [f32; 3],
    pub lyrics: Vec<LyricLine>,
}

impl MediaState {
    pub fn current_position_ms(&self) -> i64 {
        if !self.playing {
            return self.position_ms.max(0);
        }
        let elapsed = self
            .last_updated
            .map(|t| t.elapsed().as_millis() as i64)
            .unwrap_or(0);
        let pos = self.position_ms + elapsed;
        if self.duration_ms > 0 {
            pos.clamp(0, self.duration_ms)
        } else {
            pos.max(0)
        }
    }

    pub fn current_lyric(&self) -> Option<&str> {
        if self.lyrics.is_empty() {
            return None;
        }
        let pos = self.current_position_ms() + 250;
        let idx = self.lyrics.partition_point(|l| l.time_ms <= pos);
        if idx > 0 {
            Some(self.lyrics[idx - 1].text.as_str())
        } else {
            None
        }
    }
}

#[derive(Debug, Clone)]
pub struct AppAudioSession {
    pub pid: u32,
    pub name: String,
    pub volume: f32,
    pub muted: bool,
}

#[derive(Debug, Clone)]
pub struct AudioState {
    pub master_volume: f32,
    pub master_muted: bool,
    pub spectrum: [f32; 24],
    pub sessions: Vec<AppAudioSession>,
}

impl Default for AudioState {
    fn default() -> Self {
        Self {
            master_volume: 0.5,
            master_muted: false,
            spectrum: [0.0; 24],
            sessions: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct PrivacyState {
    pub mic_active: bool,
    pub cam_active: bool,
    pub mic_app: Option<String>,
    pub cam_app: Option<String>,
}

#[derive(Debug, Clone)]
pub struct BtDeviceBattery {
    pub name: String,
    pub percent: u8,
}

#[derive(Debug, Clone)]
pub struct BatteryState {
    pub has_battery: bool,
    pub percent: u8,
    pub charging: bool,
    pub on_ac: bool,
    pub bluetooth: Vec<BtDeviceBattery>,
}

impl Default for BatteryState {
    fn default() -> Self {
        Self {
            has_battery: false,
            percent: 100,
            charging: false,
            on_ac: true,
            bluetooth: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentKind {
    ClaudeCode,
    Codex,
    Antigravity,
}

impl AgentKind {
    pub fn label(&self) -> &'static str {
        match self {
            AgentKind::ClaudeCode => "Claude Code",
            AgentKind::Codex => "Codex",
            AgentKind::Antigravity => "Antigravity",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentStatus {
    Working,
    Waiting,
    Done,
    Error,
}

#[derive(Debug, Clone)]
pub struct AgentSession {
    pub id: String,
    pub kind: AgentKind,
    pub status: AgentStatus,
    pub workspace: String,
    pub last_action: String,
    pub context_pct: Option<u8>,
}

#[derive(Debug, Clone)]
pub struct PendingPermission {
    pub request_id: String,
    pub agent: AgentKind,
    pub tool_name: String,
    pub summary: String,
}

#[derive(Debug, Clone, Default)]
pub struct AgentState {
    pub sessions: Vec<AgentSession>,
    pub pending_permission: Option<PendingPermission>,
    pub demo_split_active: bool,
}

impl AgentState {
    pub fn has_live_activity(&self) -> bool {
        self.demo_split_active
            || self.pending_permission.is_some()
            || self
                .sessions
                .iter()
                .any(|s| matches!(s.status, AgentStatus::Working | AgentStatus::Waiting))
    }
}
