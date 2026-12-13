use anyhow::Result;
use island_core::{Config, MaterialMode, ShapeMode};
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    ToggleShape,
    ToggleMaterial,
    ToggleLiveCapture,
    ToggleAutoHide,
    ToggleTabDodge,
    ToggleFullscreenHide,
    DemoSplit,
    DemoPermission,
    OpenConfig,
    Quit,
}

pub struct TrayController {
    _tray: TrayIcon,
    id_shape: MenuId,
    id_material: MenuId,
    id_live: MenuId,
    id_autohide: MenuId,
    id_tabdodge: MenuId,
    id_fullscreen: MenuId,
    id_demo_split: MenuId,
    id_demo_perm: MenuId,
    id_open_cfg: MenuId,
    id_quit: MenuId,
    item_shape: MenuItem,
    item_material: MenuItem,
    item_live: MenuItem,
    item_autohide: MenuItem,
    item_tabdodge: MenuItem,
    item_fullscreen: MenuItem,
}

impl TrayController {
    pub fn new(cfg: &Config) -> Result<Self> {
        let menu = Menu::new();
        let item_shape = MenuItem::new(shape_label(cfg.shape_mode), true, None);
        let item_material = MenuItem::new(material_label(cfg.material_mode), true, None);
        let item_live = MenuItem::new(live_label(cfg.live_backdrop_capture), true, None);
        let item_autohide = MenuItem::new(autohide_label(cfg.auto_hide_when_idle), true, None);
        let item_tabdodge = MenuItem::new(tabdodge_label(cfg.cursor_yield), true, None);
        let item_fullscreen = MenuItem::new(fs_label(cfg.hide_in_fullscreen), true, None);
        let item_demo_split = MenuItem::new("Demo: Toggle Metaball Split", true, None);
        let item_demo_perm = MenuItem::new("Demo: Trigger AI Agent Permission", true, None);
        let item_open_cfg = MenuItem::new("Open config.toml", true, None);
        let item_quit = MenuItem::new("Quit Pillfer", true, None);

        let id_shape = item_shape.id().clone();
        let id_material = item_material.id().clone();
        let id_live = item_live.id().clone();
        let id_autohide = item_autohide.id().clone();
        let id_tabdodge = item_tabdodge.id().clone();
        let id_fullscreen = item_fullscreen.id().clone();
        let id_demo_split = item_demo_split.id().clone();
        let id_demo_perm = item_demo_perm.id().clone();
        let id_open_cfg = item_open_cfg.id().clone();
        let id_quit = item_quit.id().clone();

        menu.append_items(&[
            &item_shape,
            &item_material,
            &item_live,
            &item_autohide,
            &item_tabdodge,
            &item_fullscreen,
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
            id_shape,
            id_material,
            id_live,
            id_autohide,
            id_tabdodge,
            id_fullscreen,
            id_demo_split,
            id_demo_perm,
            id_open_cfg,
            id_quit,
            item_shape,
            item_material,
            item_live,
            item_autohide,
            item_tabdodge,
            item_fullscreen,
        })
    }

    pub fn sync_labels(&self, cfg: &Config) {
        self.item_shape.set_text(shape_label(cfg.shape_mode));
        self.item_material.set_text(material_label(cfg.material_mode));
        self.item_live.set_text(live_label(cfg.live_backdrop_capture));
        self.item_autohide.set_text(autohide_label(cfg.auto_hide_when_idle));
        self.item_tabdodge.set_text(tabdodge_label(cfg.cursor_yield));
        self.item_fullscreen.set_text(fs_label(cfg.hide_in_fullscreen));
    }

    pub fn poll_action(&self) -> Option<TrayAction> {
        let ev = MenuEvent::receiver().try_recv().ok()?;
        let id = &ev.id;
        if id == &self.id_shape {
            Some(TrayAction::ToggleShape)
        } else if id == &self.id_material {
            Some(TrayAction::ToggleMaterial)
        } else if id == &self.id_live {
            Some(TrayAction::ToggleLiveCapture)
        } else if id == &self.id_autohide {
            Some(TrayAction::ToggleAutoHide)
        } else if id == &self.id_tabdodge {
            Some(TrayAction::ToggleTabDodge)
        } else if id == &self.id_fullscreen {
            Some(TrayAction::ToggleFullscreenHide)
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

fn build_pill_icon() -> Result<Icon> {
    let size = 32usize;
    let mut rgba = vec![0u8; size * size * 4];
    for y in 0..size {
        for x in 0..size {
            let px = x as f32 + 0.5 - 16.0;
            let py = y as f32 + 0.5 - 16.0;
            // Rounded pill SDF (26x14, r=7)
            let hx = 13.0f32;
            let hy = 7.0f32;
            let r = 7.0f32;
            let qx = px.abs() - hx + r;
            let qy = py.abs() - hy + r;
            let d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r;
            if d <= 0.8 {
                let cov = ((-d + 0.6).clamp(0.0, 1.2) / 1.2).clamp(0.0, 1.0);
                let rim = (1.0 - (d + 1.1).abs() / 1.4).clamp(0.0, 1.0);
                let idx = (y * size + x) * 4;
                rgba[idx] = ((28.0 + rim * 170.0).min(255.0)) as u8;
                rgba[idx + 1] = ((48.0 + rim * 195.0).min(255.0)) as u8;
                rgba[idx + 2] = ((78.0 + rim * 177.0).min(255.0)) as u8;
                rgba[idx + 3] = (cov * 255.0) as u8;
            }
        }
    }
    Ok(Icon::from_rgba(rgba, size as u32, size as u32)?)
}
