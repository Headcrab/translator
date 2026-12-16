//! Native desktop bridge. Construct once on the running GUI event loop.
//! No keyboard hook or clipboard monitor: the OS delivers *our* shortcut,
//! and only its release initiates one foreground selection request.

use global_hotkey::{
    hotkey::{Code, HotKey, Modifiers},
    GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
};
use std::{
    sync::{
        atomic::{AtomicU32, Ordering},
        mpsc, Arc, Mutex, Weak,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux as platform;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as platform;

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
use windows as platform;

#[cfg(any(target_os = "macos", target_os = "windows"))]
mod native_tray;
#[cfg(target_os = "linux")]
use linux::Tray;
#[cfg(any(target_os = "macos", target_os = "windows"))]
use native_tray::Tray;

const DISABLED: u32 = u32::MAX;
const EMPTY_SELECTION: &str =
    "Нет выделенного текста. Выделите текст в другом приложении или вставьте его вручную.";
const MODIFIER_TIMEOUT: &str = "Отпустите клавиши и попробуйте ещё раз.";
const FOCUS_CHANGED: &str = "Активное окно сменилось. Снова выделите текст и повторите.";
#[cfg(any(target_os = "macos", target_os = "windows"))]
const UNSUPPORTED_CLIPBOARD: &str =
    "Буфер обмена нельзя безопасно сохранить. Скопируйте текст и вставьте его вручную.";
#[cfg(any(target_os = "macos", target_os = "windows"))]
const BUSY_CLIPBOARD: &str = "Буфер обмена занят или изменился. Повторите ещё раз.";
#[cfg(any(target_os = "macos", target_os = "windows"))]
const RESTORE_FAILED: &str = "Не удалось полностью восстановить буфер обмена.";
#[cfg(any(target_os = "macos", target_os = "windows"))]
const MAX_SNAPSHOT: usize = 32 * 1024 * 1024;

type NativeResult<T> = Result<T, &'static str>;

#[derive(PartialEq, Eq)]
pub enum DesktopEvent {
    Open,
    Toggle,
    Settings,
    Quit,
    Selection(String),
    Error(String),
}

struct Dispatch {
    sender: mpsc::Sender<DesktopEvent>,
    wake: Box<dyn Fn() + Send + Sync>,
    current: AtomicU32,
    capture: Mutex<Option<JoinHandle<()>>>,
}

// The event crates use a single process-wide callback. A weak pointer keeps
// callbacks from retaining egui or a native manager after the app closes.
static ACTIVE: Mutex<Weak<Dispatch>> = Mutex::new(Weak::new());

fn active() -> Option<Arc<Dispatch>> {
    ACTIVE.lock().ok()?.upgrade()
}

impl Dispatch {
    fn send(&self, event: DesktopEvent) {
        if self.sender.send(event).is_ok() {
            (self.wake)();
        }
    }

    fn on_shortcut(self: &Arc<Self>, event: GlobalHotKeyEvent) {
        if event.state != HotKeyState::Released || self.current.load(Ordering::Acquire) != event.id
        {
            return;
        }
        let Ok(mut task) = self.capture.lock() else {
            return;
        };
        if task.as_ref().is_some_and(|job| !job.is_finished()) {
            return;
        }
        let target = platform::foreground();
        let events = self.clone();
        // Window focus stays with the application that owns the selection
        // until selection() and any clipboard restoration finish.
        match thread::Builder::new()
            .name("selection".into())
            .spawn(move || {
                let result = platform::selection(target).and_then(check_text);
                if events.current.load(Ordering::Acquire) != event.id {
                    return;
                }
                match result {
                    Ok(text) => events.send(DesktopEvent::Selection(text)),
                    Err(message) => {
                        events.send(DesktopEvent::Open);
                        events.send(DesktopEvent::Error(message.to_owned()));
                    }
                }
            }) {
            Ok(job) => *task = Some(job),
            Err(_) => {
                self.send(DesktopEvent::Open);
                self.send(DesktopEvent::Error(
                    "Не удалось запустить чтение выделения.".to_owned(),
                ));
            }
        }
    }
}

fn check_text(text: String) -> NativeResult<String> {
    if text.trim().is_empty() || text.contains('\0') {
        Err(EMPTY_SELECTION)
    } else {
        Ok(text)
    }
}

// Native code queries only the aggregate modifier state and only *after*
// our combination was released; a stuck key cannot stall the interface.
fn wait_modifiers(mut held: impl FnMut() -> NativeResult<bool>) -> NativeResult<()> {
    let until = Instant::now() + Duration::from_millis(1800);
    while held()? {
        if Instant::now() >= until {
            return Err(MODIFIER_TIMEOUT);
        }
        thread::sleep(Duration::from_millis(16));
    }
    Ok(())
}

/// Validate the same rules as registration before saving a settings form.
pub fn validate_shortcut(modifiers: &[String], key: &str) -> Result<(), String> {
    parse_shortcut(modifiers, key).map(|_| ())
}

fn parse_shortcut(modifiers: &[String], key: &str) -> Result<Option<HotKey>, String> {
    let key = key.trim();
    if key.is_empty() {
        return Ok(None);
    }
    let mut mods = Modifiers::empty();
    for name in modifiers {
        mods |= match name.trim().to_ascii_lowercase().as_str() {
            "ctrl" | "control" => Modifiers::CONTROL,
            "shift" => Modifiers::SHIFT,
            "alt" | "option" => Modifiers::ALT,
            "win" | "windows" | "super" | "meta" | "cmd" | "command" => Modifiers::META,
            _ => return Err("Неизвестный модификатор горячей клавиши.".into()),
        }
    }
    // Limit the set to the original Qt chooser. In particular, never pass
    // arbitrary media keys to macOS, where they would require an event tap.
    let upper = key.to_ascii_uppercase();
    let function = matches!(
        upper.as_str(),
        "F1" | "F2" | "F3" | "F4" | "F5" | "F6" | "F7" | "F8" | "F9" | "F10" | "F11" | "F12"
    );
    let known = function
        || (upper.len() == 1 && upper.as_bytes()[0].is_ascii_alphanumeric())
        || matches!(
            upper.as_str(),
            "ESC"
                | "ESCAPE"
                | "TAB"
                | "SPACE"
                | "ENTER"
                | "BACKSPACE"
                | "INSERT"
                | "DELETE"
                | "HOME"
                | "END"
                | "PAGEUP"
                | "PAGEDOWN"
                | "LEFT"
                | "RIGHT"
                | "UP"
                | "DOWN"
                | "ARROWLEFT"
                | "ARROWRIGHT"
                | "ARROWUP"
                | "ARROWDOWN"
        );
    if !known {
        return Err("Выберите клавишу из списка.".into());
    }
    if mods.is_empty() && !function {
        return Err("Добавьте модификатор, чтобы горячая клавиша не мешала вводу текста.".into());
    }
    let code = upper
        .parse::<HotKey>()
        .map_err(|_| "Неизвестная горячая клавиша.")?
        .key;
    if code == Code::KeyC && mods == global_hotkey::hotkey::CMD_OR_CTRL {
        return Err(
            "Комбинация используется для копирования. Выберите другую, например Ctrl+Shift+T."
                .into(),
        );
    }
    Ok(Some(HotKey::new(Some(mods), code)))
}

pub struct Desktop {
    events: Arc<Dispatch>,
    receiver: mpsc::Receiver<DesktopEvent>,
    manager: Option<GlobalHotKeyManager>,
    binding: Option<HotKey>,
    tray: Option<Tray>,
}

impl Desktop {
    pub fn new(
        wake: impl Fn() + Send + Sync + 'static,
        rgba: Vec<u8>,
        width: u32,
        height: u32,
    ) -> Self {
        let (sender, receiver) = mpsc::channel();
        let events = Arc::new(Dispatch {
            sender,
            wake: Box::new(wake),
            current: AtomicU32::new(DISABLED),
            capture: Mutex::new(None),
        });
        if let Ok(mut slot) = ACTIVE.lock() {
            *slot = Arc::downgrade(&events);
        }
        GlobalHotKeyEvent::set_event_handler(Some(|event| {
            if let Some(events) = active() {
                events.on_shortcut(event);
            }
        }));
        let tray = Tray::new(rgba, width, height, &events);
        Self {
            events,
            receiver,
            manager: None,
            binding: None,
            tray,
        }
    }

    /// Rebinding is transactional: a conflicting shortcut does not disarm the
    /// previous shortcut. Pass an empty key to disable the binding.
    pub fn set_hotkey(&mut self, modifiers: &[String], key: &str) -> Result<(), String> {
        let next = parse_shortcut(modifiers, key)?;
        if self.binding == next {
            return Ok(());
        }
        if self.manager.is_none() {
            #[cfg(target_os = "linux")]
            linux::ensure_x11()?;
            self.manager = Some(GlobalHotKeyManager::new().map_err(|_| {
                "Системная регистрация сочетаний недоступна. Используйте ручной ввод."
            })?);
        }
        let Some(manager) = self.manager.as_ref() else {
            return Err("Нет диспетчера горячих клавиш.".into());
        };
        if let Some(shortcut) = next {
            manager
                .register(shortcut)
                .map_err(|_| "Сочетание занято или недоступно. Выберите другое.")?;
        }
        if let Some(old) = self.binding {
            if manager.unregister(old).is_err() {
                if let Some(shortcut) = next {
                    let _ = manager.unregister(shortcut);
                }
                return Err("Не удалось отключить прежнее сочетание.".into());
            }
        }
        self.events.current.store(
            next.map_or(DISABLED, |hotkey| hotkey.id()),
            Ordering::Release,
        );
        self.binding = next;
        Ok(())
    }

    /// Check before hiding, also on start-up. Linux desktops without a
    /// StatusNotifier host must keep the window accessible in the taskbar.
    pub fn tray_available(&self) -> bool {
        self.tray.as_ref().is_some_and(Tray::available)
    }

    pub fn poll(&mut self) -> Vec<DesktopEvent> {
        self.receiver.try_iter().collect()
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        self.events.current.store(DISABLED, Ordering::Release);
        if let (Some(manager), Some(key)) = (&self.manager, self.binding.take()) {
            let _ = manager.unregister(key);
        }
        if let Ok(mut slot) = ACTIVE.lock() {
            if slot.ptr_eq(&Arc::downgrade(&self.events)) {
                *slot = Weak::new();
            }
        }
        // Do not terminate in the middle of a native clipboard transaction.
        if let Ok(mut task) = self.events.capture.lock() {
            if let Some(job) = task.take() {
                let _ = job.join();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_qt_key_names_round_trip_without_repeat() {
        let keys = "A B C D E F G H I J K L M N O P Q R S T U V W X Y Z 0 1 2 3 4 5 6 7 8 9 F1 F2 F3 F4 F5 F6 F7 F8 F9 F10 F11 F12 Esc Tab Space Enter Backspace Insert Delete Home End PageUp PageDown Left Right Up Down";
        let mut ids = std::collections::HashSet::new();
        for key in keys.split_whitespace() {
            let hotkey = parse_shortcut(&["ctrl".into(), "SHIFT".into()], key)
                .unwrap()
                .unwrap();
            assert!(!hotkey.repeat && ids.insert(hotkey.id()), "{key}");
        }
        assert_eq!(ids.len(), 63);
    }

    #[test]
    fn safe_qt_settings_and_aliases() {
        let hotkey = |s: &str| parse_shortcut(&[s.into()], "T").unwrap();
        assert_eq!(hotkey("win"), hotkey("Cmd"));
        assert_eq!(hotkey("Option"), hotkey("ALT"));
        assert_eq!(hotkey("ctrl"), hotkey("Control"));
        assert_eq!(parse_shortcut(&[], "").unwrap(), None);
        assert!(parse_shortcut(&[], "F8").is_ok());
        assert!(parse_shortcut(&[], "A").is_err());
        assert!(parse_shortcut(&["BAD".into()], "T").is_err());
        assert!(parse_shortcut(&["ctrl".into()], "ctrl+C").is_err());
        assert!(parse_shortcut(&["ctrl".into()], "MediaPlayPause").is_err());
        let copy = if cfg!(target_os = "macos") {
            "cmd"
        } else {
            "ctrl"
        };
        assert!(parse_shortcut(&[copy.into()], "C").is_err());
    }

    #[test]
    fn malformed_selections_rejected_formatting_kept() {
        assert!(check_text("  \n".into()).is_err());
        assert!(check_text("non\0text".into()).is_err());
        let valid = "  Шұғыл жұмыс\n  Hello 👋\t";
        assert_eq!(check_text(valid.into()).unwrap(), valid);
    }
}
