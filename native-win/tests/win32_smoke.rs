//! Windows desktop smoke test for the actual GUI executable. The demo process
//! runs without keys, network requests, tray hooks or persistent profile writes.
//! No mouse, keyboard, clipboard, or access to unrelated windows is required.
#![cfg(windows)]

use std::{
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    process::{Child, Command},
    thread::sleep,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    UI::{
        Controls::{EM_GETPASSWORDCHAR, TCM_SETCURSEL},
        Input::KeyboardAndMouse::IsWindowEnabled,
        WindowsAndMessaging::*,
    },
};

struct Running(Child);
impl Drop for Running {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
        }
        let _ = self.0.wait();
    }
}
fn wait_for(what: &str, mut check: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !check() {
        assert!(Instant::now() < end, "timeout: {what}");
        sleep(Duration::from_millis(25));
    }
}
struct Find<'a> {
    pid: u32,
    title: &'a str,
    found: HWND,
}
unsafe extern "system" fn find_owned(window: HWND, lp: isize) -> i32 {
    let f = &mut *(lp as *mut Find<'_>);
    let mut pid = 0;
    GetWindowThreadProcessId(window, &mut pid);
    if pid == f.pid && IsWindowVisible(window) != 0 {
        let mut title = [0u16; 256];
        let n = GetWindowTextW(window, title.as_mut_ptr(), 256);
        if n > 0 && String::from_utf16_lossy(&title[..n as usize]).starts_with(f.title) {
            f.found = window;
            return 0;
        }
    }
    1
}
fn owned(pid: u32, title: &str) -> HWND {
    let mut find = Find {
        pid,
        title,
        found: std::ptr::null_mut(),
    };
    wait_for(title, || unsafe {
        EnumWindows(Some(find_owned), &mut find as *mut _ as isize);
        !find.found.is_null()
    });
    find.found
}
fn control(h: HWND, id: i32, class: &str) -> HWND {
    unsafe {
        let handle = GetDlgItem(h, id);
        assert!(!handle.is_null(), "missing control {id}");
        let mut name = [0u16; 64];
        let n = GetClassNameW(handle, name.as_mut_ptr(), 64);
        assert!(
            String::from_utf16_lossy(&name[..n as usize]).eq_ignore_ascii_case(class),
            "wrong class for {id}"
        );
        handle
    }
}
fn send(h: HWND, msg: u32, w: usize, l: isize) -> usize {
    let mut result = 0;
    assert_ne!(
        unsafe { SendMessageTimeoutW(h, msg, w, l, SMTO_ABORTIFHUNG, 3000, &mut result) },
        0,
        "failed sending {msg}"
    );
    result
}
fn read(h: HWND) -> String {
    let mut v = [0u16; 4096];
    let n = send(h, WM_GETTEXT, v.len(), v.as_mut_ptr() as isize);
    OsString::from_wide(&v[..n]).to_string_lossy().into_owned()
}

#[test]
fn native_demo_settings_and_about() {
    let path = std::env::var_os("TRANSLATOR_SMOKE_EXE")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_translator-win").into());
    let child = Running(
        Command::new(path)
            .arg("--demo")
            .spawn()
            .expect("start Translator demo"),
    );
    let pid = child.0.id();
    let main = owned(pid, "Translator Rust • Демо");
    let source = control(main, 110, "Edit");
    let out = control(main, 111, "Edit");
    assert_eq!(read(source), translator_native::EXAMPLE);
    for (id, count) in [(101, 8), (103, 30), (105, 11)] {
        assert_eq!(
            send(control(main, id, "ComboBox"), CB_GETCOUNT, 0, 0),
            count
        );
    }
    let translate = control(main, 120, "Button");
    send(translate, BM_CLICK, 0, 0);
    wait_for("demo translation", || {
        read(out).ends_with("аварийный сигнал квитирован.")
    });
    wait_for("back to ready", || unsafe {
        IsWindowEnabled(control(main, 124, "Button")) != 0
    });
    send(control(main, 124, "Button"), BM_CLICK, 0, 0);
    let settings = owned(pid, "Настройки • Translator Rust");
    assert_eq!(
        send(control(settings, 711, "ListBox"), LB_GETCOUNT, 0, 0),
        30
    );
    assert_ne!(
        send(control(settings, 730, "Edit"), EM_GETPASSWORDCHAR, 0, 0),
        0
    );
    let tab = control(settings, 700, "SysTabControl32");
    send(tab, TCM_SETCURSEL, 2, 0);
    // Programmatic TCM_SETCURSEL doesn't issue TCN_SELCHANGE.
    send(settings, WM_COMMAND, 700, 0);
    wait_for("language list", || {
        send(control(settings, 711, "ListBox"), LB_GETCOUNT, 0, 0) == 8
    });
    send(control(settings, 712, "Button"), BM_CLICK, 0, 0);
    let name = control(settings, 741, "Edit");
    wait_for("empty new language", || read(name).is_empty());
    let lang: Vec<u16> = "Қазақша • QA".encode_utf16().chain([0]).collect();
    assert_ne!(send(name, WM_SETTEXT, 0, lang.as_ptr() as isize), 0);
    send(control(settings, 781, "Button"), BM_CLICK, 0, 0);
    wait_for("settings applied", || {
        send(control(main, 101, "ComboBox"), CB_GETCOUNT, 0, 0) == 9
    });
    send(main, WM_COMMAND, 201, 0);
    let about = owned(pid, "О программе • Translator Rust");
    let mut class = [0u16; 64];
    let n = unsafe { GetClassNameW(about, class.as_mut_ptr(), 64) };
    assert_eq!(String::from_utf16_lossy(&class[..n as usize]), "#32770");
    assert_ne!(unsafe { PostMessageW(about, WM_CLOSE, 0, 0) }, 0);
    wait_for("About closed", || unsafe { IsWindowEnabled(main) != 0 });
    send(main, WM_COMMAND, 200, 0);
    wait_for("app closed", || unsafe { IsWindow(main) == 0 });
}
