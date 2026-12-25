use std::sync::Arc;
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder, TrayIconEvent};

pub const MENU_SHOW: &str = "silero-gate-show";
pub const MENU_TOGGLE: &str = "silero-gate-toggle";
pub const MENU_QUIT: &str = "silero-gate-quit";

pub struct TrayHandle {
    _tray: TrayIcon,
    toggle_item: MenuItem,
}

impl TrayHandle {
    pub fn set_gate_disabled(&self, disabled: bool) {
        self.toggle_item
            .set_text(if disabled { "Enable gate" } else { "Disable gate" });
    }
}

fn embedded_icon() -> Option<Icon> {
    let bytes = include_bytes!("../assets/icon.png");
    let image = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (width, height) = image.dimensions();
    Icon::from_rgba(image.into_raw(), width, height).ok()
}

pub fn create_tray(gate_disabled: bool) -> Result<TrayHandle, String> {
    let show_item = MenuItem::with_id(MENU_SHOW, "Show window", true, None);
    let toggle_item = MenuItem::with_id(
        MENU_TOGGLE,
        if gate_disabled {
            "Enable gate"
        } else {
            "Disable gate"
        },
        true,
        None,
    );
    let separator = PredefinedMenuItem::separator();
    let quit_item = MenuItem::with_id(MENU_QUIT, "Quit", true, None);

    let menu = Menu::new();
    menu.append(&show_item).map_err(|e| e.to_string())?;
    menu.append(&toggle_item).map_err(|e| e.to_string())?;
    menu.append(&separator).map_err(|e| e.to_string())?;
    menu.append(&quit_item).map_err(|e| e.to_string())?;

    let mut builder = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("Silero VAD Audio-Gate")
        .with_menu_on_left_click(false);
    if let Some(icon) = embedded_icon() {
        builder = builder.with_icon(icon);
    }
    let tray = builder.build().map_err(|e| e.to_string())?;
    Ok(TrayHandle {
        _tray: tray,
        toggle_item,
    })
}

pub enum TrayCommand {
    Show,
    ToggleGate,
    Quit,
}

pub fn poll_tray_commands() -> Vec<TrayCommand> {
    let mut commands = Vec::new();
    for _ in 0..20 {
        match MenuEvent::receiver().try_recv() {
            Ok(event) => {
                if event.id == MenuId::new(MENU_SHOW) {
                    commands.push(TrayCommand::Show);
                } else if event.id == MenuId::new(MENU_TOGGLE) {
                    commands.push(TrayCommand::ToggleGate);
                } else if event.id == MenuId::new(MENU_QUIT) {
                    commands.push(TrayCommand::Quit);
                }
            }
            Err(_) => break,
        }
    }
    for _ in 0..20 {
        match TrayIconEvent::receiver().try_recv() {
            Ok(TrayIconEvent::Click {
                button: tray_icon::MouseButton::Left,
                button_state: tray_icon::MouseButtonState::Up,
                ..
            }) => commands.push(TrayCommand::Show),
            Ok(TrayIconEvent::DoubleClick { .. }) => commands.push(TrayCommand::Show),
            Ok(_) => {}
            Err(_) => break,
        }
    }
    commands
}
