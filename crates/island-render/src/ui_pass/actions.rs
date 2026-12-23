use super::*;
use std::cell::OnceCell;

macro_rules! glyphs {
    ($($name:ident => $file:literal),+ $(,)?) => {
        #[derive(Clone, Copy)]
        pub(super) enum Glyph { $($name),+ }
        const SVGS: &[&[u8]] = &[$(include_bytes!(concat!("../../assets/tool-icons/", $file, ".svg"))),+];
    };
}

glyphs! {
    Copy => "copy",
    FolderOpen => "folder-open",
    ExternalLink => "external-link",
    Pin => "pin",
    Trash2 => "trash-2",
    Plus => "plus",
    Check => "check",
    Play => "play",
    Pause => "pause",
    RotateCcw => "rotate-ccw",
    QrCode => "qr-code",
    Palette => "palette",
    SlidersHorizontal => "sliders-horizontal",
    LayoutGrid => "layout-grid",
    Sun => "sun",
    Mic => "mic",
    MicOff => "mic-off",
    Coffee => "coffee",
    Cpu => "cpu",
    RefreshCw => "refresh-cw",
    FilePlus2 => "file-plus-2",
    HardDrive => "hard-drive",
    Image => "image",
    Languages => "languages",
    MousePointer2 => "mouse-pointer-2",
    EyeOff => "eye-off",
    Disc3 => "disc-3",
    Power => "power",
    Keyboard => "keyboard",
    Layers => "layers",
    Shapes => "shapes",
    ScanText => "scan-text",
    StickyNote => "sticky-note",
    Inbox => "inbox",
    Clipboard => "clipboard",
    Timer => "timer",
    Camera => "camera",
    Settings => "settings",
    AudioLines => "audio-lines",
    Terminal => "terminal",
    Lock => "lock",
    Globe => "globe",
    Search => "search",
    Clock => "clock",
    Calculator => "calculator",
    AppWindow => "app-window",
    TriangleAlert => "triangle-alert",
}

pub(super) struct Icons([OnceCell<Option<TabIcon>>; SVGS.len()]);
impl Default for Icons {
    fn default() -> Self {
        Self(std::array::from_fn(|_| OnceCell::new()))
    }
}

impl UiPass {
    pub(super) fn glyph(
        &self,
        ctx: &DrawContext<'_>,
        glyph: Glyph,
        x: f32,
        y: f32,
        opacity: f32,
    ) -> bool {
        let i = glyph as usize;
        self.actions.0[i]
            .get_or_init(|| TabIcon::new(ctx, SVGS[i]))
            .as_ref()
            .is_some_and(|icon| icon.draw(x - ICON_SIZE / 2., y - ICON_SIZE / 2., opacity))
    }

    // Keep the same hit box and show the localized verb in place on hover/focus.
    pub(super) fn action(
        &self,
        ctx: &DrawContext<'_>,
        snap: &UiSnapshot<'_>,
        z: HitZone,
        icon: Glyph,
        label: &str,
        a: f32,
    ) {
        let reveal = z.right - z.left >= 38.
            && (snap.keyboard_focus == Some(z.id)
                || z.contains(snap.cursor_xy[0], snap.cursor_xy[1]));
        if reveal
            || !self.glyph(
                ctx,
                icon,
                (z.left + z.right) * 0.5,
                (z.top + z.bottom) * 0.5,
                a,
            )
        {
            draw_text(
                ctx,
                label,
                &self.font_small_center,
                D2D_RECT_F {
                    left: z.left,
                    top: z.top,
                    right: z.right,
                    bottom: z.bottom,
                },
                color(1., 1., 1., a),
            );
        }
    }

    pub(super) fn caption(
        &self,
        ctx: &DrawContext<'_>,
        icon: Glyph,
        label: &str,
        mut rect: D2D_RECT_F,
        a: f32,
    ) {
        let mut metrics = DWRITE_TEXT_METRICS::default();
        if let Some(layout) = ctx.layout(
            label,
            &self.font_small_center,
            1000.,
            rect.bottom - rect.top,
        ) && unsafe { layout.GetMetrics(&mut metrics) }.is_ok()
            && metrics.width + 28. < rect.right - rect.left
            && self.glyph(
                ctx,
                icon,
                (rect.left + rect.right - metrics.width) * 0.5 - 3.,
                (rect.top + rect.bottom) * 0.5,
                a,
            )
        {
            rect.left += 20.;
        }
        draw_text(
            ctx,
            label,
            &self.font_small_center,
            rect,
            color(1., 1., 1., a),
        );
    }
}

pub(super) fn command(action: &island_core::PaletteAction) -> Glyph {
    use Glyph::*;
    use island_core::{BuiltinCmd::*, PaletteAction::*, quick::Tool};
    match action {
        Lookup(_) => Calculator,
        Waiting(_) => Clock,
        Noop => Search,
        CopyText(_) => Copy,
        LaunchPath(_) => AppWindow,
        LaunchCmd(_) => Terminal,
        OpenUrl(_) => Globe,
        Builtin(cmd) => match cmd {
            ToggleShape => Shapes,
            ToggleMaterial => Layers,
            ToggleVinyl => Disc3,
            TriggerOcr => ScanText,
            OpenNotes => StickyNote,
            OpenShelf => Inbox,
            OpenClips | OpenTool(Tool::Clipboard) => Clipboard,
            TogglePomodoro | OpenClocks | OpenTool(Tool::Focus) => Timer,
            OpenQuickActions => LayoutGrid,
            OpenSettings | OpenTool(Tool::Settings) => Settings,
            OpenTerminal => Terminal,
            OpenExplorer => FolderOpen,
            LockWorkstation => Lock,
            OpenTool(Tool::Hardware) => Cpu,
            OpenTool(Tool::Audio) => AudioLines,
            OpenTool(Tool::Camera) => Camera,
        },
    }
}
