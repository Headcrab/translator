use super::{active, DesktopEvent, Dispatch};
use std::sync::Arc;
use tray_icon::{
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
    Icon, MouseButton, TrayIcon, TrayIconBuilder, TrayIconEvent,
};

pub(super) struct Tray(#[allow(dead_code)] TrayIcon);

impl Tray {
    pub(super) fn new(rgba: Vec<u8>, width: u32, height: u32, _: &Arc<Dispatch>) -> Option<Self> {
        let menu = Menu::new();
        let open = MenuItem::with_id("translator.open", "Открыть окно", true, None);
        let settings = MenuItem::with_id("translator.settings", "Настройки", true, None);
        let quit = MenuItem::with_id("translator.quit", "Выход", true, None);
        menu.append_items(&[&open, &settings, &PredefinedMenuItem::separator(), &quit])
            .ok()?;
        let tray = TrayIconBuilder::new()
            .with_id("translator.tray")
            .with_tooltip("LLM Translator")
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_icon(Icon::from_rgba(rgba, width, height).ok()?)
            .build()
            .ok()?;
        MenuEvent::set_event_handler(Some(Arc::new(|event| {
            let Some(events) = active() else { return };
            let action = match event.id.0.as_str() {
                "translator.open" => DesktopEvent::Open,
                "translator.settings" => DesktopEvent::Settings,
                "translator.quit" => DesktopEvent::Quit,
                _ => return,
            };
            events.send(action);
        })));
        TrayIconEvent::set_event_handler(Some(|event: TrayIconEvent| {
            // Windows delivers a separate double-click event. A macOS status
            // item exposes one activation; the context menu is on right click.
            let id = match event {
                #[cfg(target_os = "windows")]
                TrayIconEvent::DoubleClick {
                    id,
                    button: MouseButton::Left,
                    ..
                } => id,
                #[cfg(target_os = "macos")]
                TrayIconEvent::Click {
                    id,
                    button: MouseButton::Left,
                    button_state: tray_icon::MouseButtonState::Up,
                    ..
                } => id,
                _ => return,
            };
            if id.0 == "translator.tray" {
                if let Some(events) = active() {
                    events.send(DesktopEvent::Toggle);
                }
            }
        }));
        Some(Self(tray))
    }

    pub(super) fn available(&self) -> bool {
        true
    }
}
