//! Native X11 PRIMARY and freedesktop StatusNotifierItem, no GTK or helper
//! executable. PRIMARY is intentionally distinct from the Ctrl+C clipboard.
use super::{wait_modifiers, DesktopEvent, Dispatch, NativeResult, EMPTY_SELECTION, FOCUS_CHANGED};
use arboard::{Clipboard, GetExtLinux, LinuxClipboardKind};
use ksni::blocking::TrayMethods;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Weak,
};
use x11rb::{
    connection::Connection,
    protocol::{
        xkb,
        xproto::{AtomEnum, ConnectionExt, KeyButMask},
    },
};

pub(super) fn ensure_x11() -> NativeResult<()> {
    if std::env::var_os("WAYLAND_DISPLAY").is_some()
        || std::env::var("XDG_SESSION_TYPE").is_ok_and(|s| s.eq_ignore_ascii_case("wayland"))
    {
        return Err("На Wayland глобальная клавиша недоступна. Вставьте текст вручную или войдите в сеанс X11.");
    }
    // The hotkey crate starts its X11 connection asynchronously. Verify that
    // it can actually connect, rather than displaying false success.
    let (conn, _) = x11rb::connect(None).map_err(|_| "Глобальная клавиша требует сеанса X11.")?;
    let xkb_error = "Сервер X11 не поддерживает XKB.";
    let reply = xkb::ConnectionExt::xkb_use_extension(&conn, 1, 0)
        .map_err(|_| xkb_error)?
        .reply()
        .map_err(|_| xkb_error)?;
    if !reply.supported {
        return Err(xkb_error);
    }
    Ok(())
}

const X11_ERROR: &str = "Нет доступа к выделению X11.";
type Owner = (u32, u32);

fn focused_owner(conn: &impl Connection) -> NativeResult<Owner> {
    let focus = conn.get_input_focus().map_err(|_| X11_ERROR)?;
    let owner = conn
        .get_selection_owner(AtomEnum::PRIMARY.into())
        .map_err(|_| X11_ERROR)?;
    Ok((
        focus.reply().map_err(|_| X11_ERROR)?.focus,
        owner.reply().map_err(|_| X11_ERROR)?.owner,
    ))
}

pub(super) fn foreground() -> NativeResult<Owner> {
    let (conn, _) = x11rb::connect(None).map_err(|_| X11_ERROR)?;
    focused_owner(&conn)
}

pub(super) fn selection(target: NativeResult<Owner>) -> NativeResult<String> {
    let target = target?;
    let (conn, screen) = x11rb::connect(None).map_err(|_| X11_ERROR)?;
    let root = conn.setup().roots[screen].root;
    let mask = KeyButMask::CONTROL | KeyButMask::SHIFT | KeyButMask::MOD1 | KeyButMask::MOD4;
    wait_modifiers(|| {
        let flags = conn
            .query_pointer(root)
            .map_err(|_| X11_ERROR)?
            .reply()
            .map_err(|_| X11_ERROR)?
            .mask;
        Ok(flags.intersects(mask))
    })?;
    // Empty PRIMARY is an error, never a reason to read CLIPBOARD.
    if target.1 == 0 {
        return Err(EMPTY_SELECTION);
    }
    if focused_owner(&conn)? != target {
        return Err(FOCUS_CHANGED);
    }
    let text = Clipboard::new()
        .map_err(|_| X11_ERROR)?
        .get()
        .clipboard(LinuxClipboardKind::Primary)
        .text()
        .map_err(|_| EMPTY_SELECTION)?;
    if focused_owner(&conn)? != target {
        return Err(FOCUS_CHANGED);
    }
    Ok(text)
}

struct Status {
    events: Weak<Dispatch>,
    online: Arc<AtomicBool>,
    icon: ksni::Icon,
}

impl Status {
    fn notify(&self, event: DesktopEvent) {
        if let Some(events) = self.events.upgrade() {
            events.send(event);
        }
    }
}

impl ksni::Tray for Status {
    fn id(&self) -> String {
        "translator-rs".into()
    }
    fn title(&self) -> String {
        "LLM Translator".into()
    }
    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip {
            title: self.title(),
            ..Default::default()
        }
    }
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        vec![self.icon.clone()]
    }
    fn activate(&mut self, _: i32, _: i32) {
        self.notify(DesktopEvent::Toggle);
    }

    fn watcher_offline(&self, _: ksni::OfflineReason) -> bool {
        if self.online.swap(false, Ordering::AcqRel) {
            // Restore any hidden window when the host disappears.
            self.notify(DesktopEvent::Open);
        }
        true
    }
    fn watcher_online(&self) {
        self.online.store(true, Ordering::Release);
        if let Some(events) = self.events.upgrade() {
            (events.wake)();
        }
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::{menu::StandardItem, MenuItem};
        let item = |label: &str, action: fn() -> DesktopEvent| {
            StandardItem {
                label: label.into(),
                activate: Box::new(move |tray: &mut Self| tray.notify(action())),
                ..Default::default()
            }
            .into()
        };
        vec![
            item("Открыть окно", || DesktopEvent::Open),
            item("Настройки", || DesktopEvent::Settings),
            MenuItem::Separator,
            item("Выход", || DesktopEvent::Quit),
        ]
    }
}

pub(super) struct Tray {
    handle: ksni::blocking::Handle<Status>,
    online: Arc<AtomicBool>,
}

impl Tray {
    pub(super) fn new(
        mut rgba: Vec<u8>,
        width: u32,
        height: u32,
        events: &Arc<Dispatch>,
    ) -> Option<Self> {
        if width == 0
            || height == 0
            || width.checked_mul(height)?.checked_mul(4)? as usize != rgba.len()
        {
            return None;
        }
        for pixel in rgba.as_chunks_mut::<4>().0 {
            pixel.rotate_right(1); // RGBA -> SNI network-order ARGB
        }
        let online = Arc::new(AtomicBool::new(true));
        let status = Status {
            events: Arc::downgrade(events),
            online: online.clone(),
            icon: ksni::Icon {
                width: i32::try_from(width).ok()?,
                height: i32::try_from(height).ok()?,
                data: rgba,
            },
        };
        // Do not assume SNI support: a session bus without a notifier host
        // cannot be used to bring a hidden application back.
        let handle = status.spawn().ok()?;
        Some(Self { handle, online })
    }

    pub(super) fn available(&self) -> bool {
        self.online.load(Ordering::Acquire) && !self.handle.is_closed()
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        let _ = self.handle.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::{parse_shortcut, Desktop};
    use global_hotkey::GlobalHotKeyManager;
    use std::{
        io::Write,
        process::{Child, Command, Stdio},
        sync::mpsc,
        thread,
        time::Duration,
    };

    // A real external selection owner, independent of the desktop bridge.
    struct Owner(Child);
    impl Drop for Owner {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    fn set(which: &str, text: &str) -> Owner {
        let mut process = Command::new("xclip")
            .args(["-quiet", "-selection", which, "-in"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        process
            .stdin
            .take()
            .unwrap()
            .write_all(text.as_bytes())
            .unwrap();
        thread::sleep(Duration::from_millis(100));
        Owner(process)
    }
    fn read(which: &str) -> Vec<u8> {
        let output = Command::new("xclip")
            .args(["-selection", which, "-out"])
            .output()
            .unwrap();
        assert!(output.status.success());
        output.stdout
    }
    fn keys(args: &[&str]) {
        assert!(Command::new("xdotool")
            .args(args)
            .status()
            .unwrap()
            .success());
    }

    #[test]
    #[ignore = "Use only on isolated Xvfb with xclip + xdotool and TRANSLATOR_ISOLATED_X11=1"]
    fn external_primary_rebind_release_and_clipboard() {
        assert_eq!(std::env::var("TRANSLATOR_ISOLATED_X11").as_deref(), Ok("1"));
        let (tx, rx) = mpsc::channel();
        let mut desktop = Desktop::new(
            move || {
                let _ = tx.send(());
            },
            vec![255; 4],
            1,
            1,
        );
        let mods = ["ctrl".to_string(), "shift".to_string()];
        desktop.set_hotkey(&mods, "T").unwrap();
        desktop.set_hotkey(&mods, "T").unwrap();
        let previous = "Separate clipboard 🧭";
        let selection = "  Слоним · Қазақстан\n  Hello!  ";
        let _clipboard = set("clipboard", previous);
        let primary = set("primary", selection);
        assert_eq!(read("primary"), selection.as_bytes());
        keys(&["keydown", "ctrl", "keydown", "shift", "key", "t"]);
        assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
        keys(&["keyup", "shift", "keyup", "ctrl"]);
        rx.recv_timeout(Duration::from_secs(3)).unwrap();
        assert!(desktop.poll() == [DesktopEvent::Selection(selection.into())]);
        assert_eq!(read("clipboard"), previous.as_bytes());

        let occupied = GlobalHotKeyManager::new().unwrap();
        let reserved = parse_shortcut(&mods, "Y").unwrap().unwrap();
        occupied.register(reserved).unwrap();
        assert!(desktop.set_hotkey(&mods, "Y").is_err());
        keys(&["key", "ctrl+shift+t"]);
        rx.recv_timeout(Duration::from_secs(3)).unwrap();
        assert!(desktop.poll() == [DesktopEvent::Selection(selection.into())]);

        desktop.set_hotkey(&mods, "F7").unwrap();
        keys(&["key", "ctrl+shift+t"]);
        assert!(rx.recv_timeout(Duration::from_millis(250)).is_err());
        drop(primary);
        keys(&["key", "ctrl+shift+F7"]);
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        rx.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(matches!(
            desktop.poll().as_slice(),
            [DesktopEvent::Open, DesktopEvent::Error(_)]
        ));
        assert_eq!(read("clipboard"), previous.as_bytes());

        desktop.set_hotkey(&[], "").unwrap();
        keys(&["key", "ctrl+shift+F7"]);
        assert!(rx.recv_timeout(Duration::from_millis(250)).is_err());
        assert_eq!(read("clipboard"), previous.as_bytes());
    }
}
