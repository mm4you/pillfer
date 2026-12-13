use anyhow::Result;
use island_core::{Config, MaterialMode, ShapeMode};
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    OpenPalette,
    TriggerOcr,
    ToggleShape,
    ToggleMaterial,
    ToggleVinyl,
    ToggleLiveCapture,
    ToggleAutoHide,
    ToggleTabDodge,
    ToggleFullscreenHide,
    ToggleStartup,
    DemoSplit,
    DemoPermission,
    OpenConfig,
    Quit,
}

pub struct TrayController {
    _tray: TrayIcon,
    id_palette: MenuId,
    id_ocr: MenuId,
    id_shape: MenuId,
    id_material: MenuId,
    id_vinyl: MenuId,
    id_live: MenuId,
    id_autohide: MenuId,
    id_tabdodge: MenuId,
    id_fullscreen: MenuId,
    id_startup: MenuId,
    id_demo_split: MenuId,
    id_demo_perm: MenuId,
    id_open_cfg: MenuId,
    id_quit: MenuId,
    item_shape: MenuItem,
    item_material: MenuItem,
    item_vinyl: MenuItem,
    item_live: MenuItem,
    item_autohide: MenuItem,
    item_tabdodge: MenuItem,
    item_fullscreen: MenuItem,
    item_startup: MenuItem,
}

impl TrayController {
    pub fn new(cfg: &Config) -> Result<Self> {
        let menu = Menu::new();
        let item_palette = MenuItem::new("Command Palette (Alt+Space)", true, None);
        let item_ocr = MenuItem::new("Screenshot + OCR (Ctrl+Shift+O)", true, None);
        let item_shape = MenuItem::new(shape_label(cfg.shape_mode), true, None);
        let item_material = MenuItem::new(material_label(cfg.material_mode), true, None);
        let item_vinyl = MenuItem::new(vinyl_label(cfg.vinyl_artwork), true, None);
        let item_live = MenuItem::new(live_label(cfg.live_backdrop_capture), true, None);
        let item_autohide = MenuItem::new(autohide_label(cfg.auto_hide_when_idle), true, None);
        let item_tabdodge = MenuItem::new(tabdodge_label(cfg.cursor_yield), true, None);
        let item_fullscreen = MenuItem::new(fs_label(cfg.hide_in_fullscreen), true, None);
        let item_startup = MenuItem::new(startup_label(cfg.run_at_startup), true, None);
        let item_demo_split = MenuItem::new("Demo: Toggle Metaball Split", true, None);
        let item_demo_perm = MenuItem::new("Demo: Trigger AI Agent Permission", true, None);
        let item_open_cfg = MenuItem::new("Open config.toml", true, None);
        let item_quit = MenuItem::new("Quit Pillfer", true, None);

        let id_palette = item_palette.id().clone();
        let id_ocr = item_ocr.id().clone();
        let id_shape = item_shape.id().clone();
        let id_material = item_material.id().clone();
        let id_vinyl = item_vinyl.id().clone();
        let id_live = item_live.id().clone();
        let id_autohide = item_autohide.id().clone();
        let id_tabdodge = item_tabdodge.id().clone();
        let id_fullscreen = item_fullscreen.id().clone();
        let id_startup = item_startup.id().clone();
        let id_demo_split = item_demo_split.id().clone();
        let id_demo_perm = item_demo_perm.id().clone();
        let id_open_cfg = item_open_cfg.id().clone();
        let id_quit = item_quit.id().clone();

        menu.append_items(&[
            &item_palette,
            &item_ocr,
            &PredefinedMenuItem::separator(),
            &item_shape,
            &item_material,
            &item_vinyl,
            &item_live,
            &item_autohide,
            &item_tabdodge,
            &item_fullscreen,
            &item_startup,
            &PredefinedMenuItem::separator(),
            &item_demo_split,
            &item_demo_perm,
            &PredefinedMenuItem::separator(),
            &item_open_cfg,
            &item_quit,
        ])?;

        let icon = build_pill_icon()?;
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("Pillfer — Dynamic Island (Liquid Glass)")
            .with_icon(icon)
            .build()?;

        Ok(Self {
            _tray: tray,
            id_palette,
            id_ocr,
            id_shape,
            id_material,
            id_vinyl,
            id_live,
            id_autohide,
            id_tabdodge,
            id_fullscreen,
            id_startup,
            id_demo_split,
            id_demo_perm,
            id_open_cfg,
            id_quit,
            item_shape,
            item_material,
            item_vinyl,
            item_live,
            item_autohide,
            item_tabdodge,
            item_fullscreen,
            item_startup,
        })
    }

    pub fn sync_labels(&self, cfg: &Config) {
        self.item_shape.set_text(shape_label(cfg.shape_mode));
        self.item_material.set_text(material_label(cfg.material_mode));
        self.item_vinyl.set_text(vinyl_label(cfg.vinyl_artwork));
        self.item_live.set_text(live_label(cfg.live_backdrop_capture));
        self.item_autohide.set_text(autohide_label(cfg.auto_hide_when_idle));
        self.item_tabdodge.set_text(tabdodge_label(cfg.cursor_yield));
        self.item_fullscreen.set_text(fs_label(cfg.hide_in_fullscreen));
        self.item_startup.set_text(startup_label(cfg.run_at_startup));
    }

    pub fn poll_action(&self) -> Option<TrayAction> {
        let ev = MenuEvent::receiver().try_recv().ok()?;
        let id = &ev.id;
        if id == &self.id_palette {
            Some(TrayAction::OpenPalette)
        } else if id == &self.id_ocr {
            Some(TrayAction::TriggerOcr)
        } else if id == &self.id_shape {
            Some(TrayAction::ToggleShape)
        } else if id == &self.id_material {
            Some(TrayAction::ToggleMaterial)
        } else if id == &self.id_vinyl {
            Some(TrayAction::ToggleVinyl)
        } else if id == &self.id_live {
            Some(TrayAction::ToggleLiveCapture)
        } else if id == &self.id_autohide {
            Some(TrayAction::ToggleAutoHide)
        } else if id == &self.id_tabdodge {
            Some(TrayAction::ToggleTabDodge)
        } else if id == &self.id_fullscreen {
            Some(TrayAction::ToggleFullscreenHide)
        } else if id == &self.id_startup {
            Some(TrayAction::ToggleStartup)
        } else if id == &self.id_demo_split {
            Some(TrayAction::DemoSplit)
        } else if id == &self.id_demo_perm {
            Some(TrayAction::DemoPermission)
        } else if id == &self.id_open_cfg {
            Some(TrayAction::OpenConfig)
        } else if id == &self.id_quit {
            Some(TrayAction::Quit)
        } else {
            None
        }
    }
}

fn shape_label(s: ShapeMode) -> &'static str {
    match s {
        ShapeMode::FloatingPill => "Shape: Floating Pill (Switch to Notch)",
        ShapeMode::MacBookNotch => "Shape: MacBook Notch (Switch to Pill)",
    }
}

fn material_label(m: MaterialMode) -> &'static str {
    match m {
        MaterialMode::LiquidGlass => "Material: Liquid Glass (Switch to Obsidian)",
        MaterialMode::Obsidian => "Material: Obsidian Black (Switch to Glass)",
    }
}

fn live_label(on: bool) -> &'static str {
    if on {
        "Live Optical Refraction: ON"
    } else {
        "Live Optical Refraction: OFF (Wallpaper)"
    }
}

fn autohide_label(on: bool) -> &'static str {
    if on {
        "Auto-Hide Liquid Drop: ON"
    } else {
        "Auto-Hide Liquid Drop: OFF (Always Visible)"
    }
}

fn tabdodge_label(on: bool) -> &'static str {
    if on {
        "Tab Auto-Dodge: ON"
    } else {
        "Tab Auto-Dodge: OFF"
    }
}

fn fs_label(on: bool) -> &'static str {
    if on {
        "Hide in Fullscreen: ON"
    } else {
        "Hide in Fullscreen: OFF"
    }
}

fn vinyl_label(on: bool) -> &'static str {
    if on {
        "Vinyl Record Art: ON"
    } else {
        "Vinyl Record Art: OFF"
    }
}

fn startup_label(on: bool) -> &'static str {
    if on {
        "Run at Windows Startup: ON"
    } else {
        "Run at Windows Startup: OFF"
    }
}

fn build_pill_icon() -> Result<Icon> {
    let size = 32usize;
    let mut rgba = vec![0u8; size * size * 4];
    for y in 0..size {
        for x in 0..size {
            let px = x as f32 + 0.5 - 16.0;
            let py = y as f32 + 0.5 - 16.0;
            // Pitch-black Pillfer capsule (28x15, r=7.5) with crisp left white dot
            let hx = 14.0f32;
            let hy = 7.5f32;
            let r = 7.5f32;
            let qx = px.abs() - hx + r;
            let qy = py.abs() - hy + r;
            let d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r;
            if d <= 0.8 {
                let cov = ((-d + 0.6).clamp(0.0, 1.2) / 1.2).clamp(0.0, 1.0);
                let rim = (1.0 - (d + 0.7).abs() / 1.0).clamp(0.0, 1.0);
                let dot_dist = ((px + 7.5).powi(2) + py.powi(2)).sqrt();
                let dot = ((2.4 - dot_dist) / 1.0).clamp(0.0, 1.0);
                let idx = (y * size + x) * 4;
                let base_r = 12.0 + rim * 64.0;
                let base_g = 13.0 + rim * 68.0;
                let base_b = 16.0 + rim * 76.0;
                rgba[idx] = (base_r * (1.0 - dot) + 252.0 * dot).min(255.0) as u8;
                rgba[idx + 1] = (base_g * (1.0 - dot) + 252.0 * dot).min(255.0) as u8;
                rgba[idx + 2] = (base_b * (1.0 - dot) + 255.0 * dot).min(255.0) as u8;
                rgba[idx + 3] = (cov * 255.0) as u8;
            }
        }
    }
    Ok(Icon::from_rgba(rgba, size as u32, size as u32)?)
}
