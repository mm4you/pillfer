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
    Tools,
    AudioMixer,
    Agents,
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolsSubTab {
    Shelf,
    Camera,
    Clips,
    Focus,
    Notes,
    Palette,
}

/// Each list retains its own position when switching tools.
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToolPage(usize);

impl ToolPage {
    pub const ROWS: usize = 3;

    pub fn count(len: usize) -> usize {
        len.div_ceil(Self::ROWS).max(1)
    }

    pub fn index(self) -> usize {
        self.0
    }

    pub fn offset(self) -> usize {
        self.0 * Self::ROWS
    }

    pub fn advance(&mut self, delta: i32, len: usize) {
        self.0 = self.0.saturating_add_signed(delta as isize).min(Self::count(len) - 1);
    }
}

#[derive(Debug, Clone)]
pub struct ShelfItem {
    pub id: u64,
    pub path: String,
    pub name: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone)]
pub enum ClipPixels {
    Raw(Vec<u8>),
    Compressed { bytes: Vec<u8>, original_len: usize },
}

impl ClipPixels {
    pub fn retained_bytes(&self) -> usize {
        match self {
            Self::Raw(bytes) | Self::Compressed { bytes, .. } => bytes.capacity(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ClipImage {
    pub pixels: ClipPixels,
    pub digest: [u8; 32],
    pub v5: bool,
    pub thumbnail: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone)]
pub struct QrView {
    pub dark: Vec<bool>,
    pub width: usize,
    pub label: String,
    pub file: bool,
}

#[derive(Debug, Clone)]
pub struct ClipEntry {
    pub id: u64,
    pub preview: String,
    pub full_text: String,
    pub image: Option<std::sync::Arc<ClipImage>>,
}

#[derive(Debug, Clone)]
pub struct PomodoroState {
    pub total_secs: u32,
    pub remaining_secs: u32,
    pub running: bool,
    pub finished_flash: f32,
    frac_accum: f32,
}

impl PomodoroState {
    pub fn new(minutes: u32) -> Self {
        let secs = minutes.clamp(1, 180) * 60;
        Self {
            total_secs: secs,
            remaining_secs: secs,
            running: false,
            finished_flash: 0.0,
            frac_accum: 0.0,
        }
    }

    pub fn toggle(&mut self) {
        if self.remaining_secs == 0 {
            self.remaining_secs = self.total_secs;
        }
        self.running = !self.running;
        self.finished_flash = 0.0;
    }

    pub fn reset(&mut self) {
        self.running = false;
        self.remaining_secs = self.total_secs;
        self.frac_accum = 0.0;
        self.finished_flash = 0.0;
    }

    pub fn set_minutes(&mut self, minutes: u32) {
        let secs = minutes.clamp(1, 180) * 60;
        self.total_secs = secs;
        self.remaining_secs = secs;
        self.running = false;
        self.frac_accum = 0.0;
        self.finished_flash = 0.0;
    }

    pub fn adjusted_minutes(&self, delta: i32) -> Option<u32> {
        let next = (self.total_secs / 60).checked_add_signed(delta)?;
        if !(1..=180).contains(&next) || next * 60 == self.total_secs {
            return None;
        }
        let elapsed = self.total_secs.saturating_sub(self.remaining_secs);
        (self.remaining_secs == 0 || next * 60 > elapsed).then_some(next)
    }

    pub fn adjust_minutes(&mut self, delta: i32) -> Option<u32> {
        let next = self.adjusted_minutes(delta)?;
        if self.remaining_secs == 0 {
            self.set_minutes(next);
        } else {
            self.remaining_secs = next * 60 - (self.total_secs - self.remaining_secs);
            self.total_secs = next * 60;
        }
        Some(next)
    }

    /// Returns `true` on the exact frame the timer hits 00:00.
    pub fn tick(&mut self, dt_sec: f32) -> bool {
        if self.finished_flash > 0.0 {
            self.finished_flash = (self.finished_flash - dt_sec).max(0.0);
        }
        if !self.running {
            return false;
        }
        self.frac_accum += dt_sec.max(0.0);
        while self.frac_accum >= 1.0 {
            self.frac_accum -= 1.0;
            if self.remaining_secs > 0 {
                self.remaining_secs -= 1;
            }
            if self.remaining_secs == 0 {
                self.running = false;
                self.finished_flash = 3.5;
                self.frac_accum = 0.0;
                return true;
            }
        }
        false
    }

    pub fn progress(&self) -> f32 {
        if self.total_secs == 0 {
            return 0.0;
        }
        1.0 - (self.remaining_secs as f32 / self.total_secs as f32).clamp(0.0, 1.0)
    }

    pub fn formatted(&self) -> String {
        let m = self.remaining_secs / 60;
        let s = self.remaining_secs % 60;
        format!("{m:02}:{s:02}")
    }
}

#[derive(Debug, Clone, Copy)]
pub struct BrightnessState {
    pub supported: bool,
    pub level: u8,
}

impl Default for BrightnessState {
    fn default() -> Self {
        Self {
            supported: false,
            level: 80,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ToastState {
    pub title: ToastText,
    pub body: ToastText,
    pub error: bool,
    pub remaining_sec: f32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToastText {
    Literal(String),
    Key(&'static str),
    Template(&'static str, &'static str, String),
}

impl From<String> for ToastText {
    fn from(text: String) -> Self {
        Self::Literal(text)
    }
}

impl From<&str> for ToastText {
    fn from(text: &str) -> Self {
        Self::Literal(text.to_owned())
    }
}

impl ToastText {
    pub fn resolve<'a>(&'a self, locale: &'a crate::i18n::Locale) -> std::borrow::Cow<'a, str> {
        match self {
            Self::Literal(text) => text.as_str().into(),
            Self::Key(key) => locale.t(key).into(),
            Self::Template(key, name, value) => locale.format(key, &[(name, value)]).into(),
        }
    }
}

impl ToastState {
    pub fn label(&self, locale: &crate::i18n::Locale) -> String {
        format!("{} · {}", self.title.resolve(locale), self.body.resolve(locale))
    }

    pub fn tick(&mut self, elapsed: f32, paused: bool) -> bool {
        if !paused {
            self.remaining_sec = (self.remaining_sec - elapsed).max(0.);
        }
        self.remaining_sec > 0.
    }
}

#[test]
fn feedback_counts_only_visible_time() {
    let mut toast = ToastState {
        title: "".into(), body: "".into(), error: true, remaining_sec: 3.,
    };
    assert!(toast.tick(1., false));
    assert!(toast.tick(7., true));
    assert_eq!(toast.remaining_sec, 2.);
    assert!(!toast.tick(2., false));
    assert!(!toast.tick(1., true));
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuiltinCmd {
    ToggleShape,
    ToggleMaterial,
    ToggleVinyl,
    TriggerOcr,
    OpenNotes,
    OpenShelf,
    OpenClips,
    TogglePomodoro,
    OpenClocks,
    OpenQuickActions,
    OpenTool(crate::quick::Tool),
    OpenSettings,
    OpenTerminal,
    OpenExplorer,
    LockWorkstation,
}

#[derive(Debug, Clone)]
pub enum PaletteAction {
    Lookup(crate::conversion::Lookup),
    Waiting(u64),
    Noop,
    CopyText(String),
    LaunchPath(String),
    LaunchCmd(String),
    OpenUrl(String),
    Builtin(BuiltinCmd),
}

#[derive(Debug, Clone)]
pub struct PaletteEntry {
    pub title: String,
    pub subtitle: String,
    pub action: PaletteAction,
}

#[derive(Debug, Clone, Default)]
pub struct PaletteState {
    pub query: String,
    pub results: Vec<PaletteEntry>,
    pub selected: usize,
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
    pub artwork_rgba: Option<std::sync::Arc<[u8]>>,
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

#[derive(Debug, Clone, PartialEq)]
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

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PrivacyState {
    pub mic_active: bool,
    pub cam_active: bool,
    pub mic_app: Option<String>,
    pub cam_app: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BtDeviceBattery {
    pub container: Option<u128>,
    pub name: String,
    pub percent: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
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

#[cfg(test)]
mod tests {
    use super::PomodoroState;

    #[test]
    fn pomodoro_ticks_finishes_and_resets() {
        let mut p = PomodoroState::new(1);
        assert_eq!(p.formatted(), "01:00");
        p.toggle();
        assert!(p.running);
        assert!(!p.tick(30.0));
        assert_eq!(p.formatted(), "00:30");
        assert!(p.tick(30.5));
        assert!(!p.running);
        assert_eq!(p.remaining_secs, 0);
        assert!(p.finished_flash > 1.0);
        p.reset();
        assert_eq!(p.remaining_secs, 60);
    }
}

#[cfg(test)]
mod tool_page_tests {
    use super::ToolPage;

    #[test]
    fn every_stored_item_is_reachable() {
        for len in 1..=18 {
            let mut page = ToolPage::default();
            let mut seen = Vec::new();
            for _ in 0..ToolPage::count(len) {
                seen.extend((0..len).skip(page.offset()).take(ToolPage::ROWS));
                page.advance(1, len);
            }
            assert_eq!(seen, (0..len).collect::<Vec<_>>());
            assert!(page.offset() < len);
        }
    }

    #[test]
    fn shrinking_lists_and_large_scroll_deltas_are_clamped() {
        let mut page = ToolPage::default();
        page.advance(100, 12);
        assert_eq!(page.index(), 3);
        page.advance(0, 4);
        assert_eq!(page.index(), 1);
        page.advance(-100, 4);
        assert_eq!(page.index(), 0);
        page.advance(1, 0);
        assert_eq!(page.index(), 0);
    }
}

#[test]
fn pomodoro_adjusts_minutes_without_resetting_elapsed_time() {
    let mut timer = PomodoroState::new(2);
    timer.toggle();
    timer.tick(75.0);
    assert_eq!(timer.remaining_secs, 45);
    assert_eq!(timer.adjust_minutes(-1), None);
    assert_eq!(timer.adjust_minutes(1), Some(3));
    assert_eq!(timer.remaining_secs, 105);
    assert!(timer.running);
    timer.toggle();
    assert_eq!(timer.adjust_minutes(-1), Some(2));
    assert_eq!(timer.remaining_secs, 45);
    assert!(!timer.running);
    assert_eq!(PomodoroState::new(180).adjusted_minutes(1), None);
}
