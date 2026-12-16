//! One explicit copy on release. Saved Win32 clipboard formats are copied
//! into owned, movable HGLOBALs before Ctrl+C, not cleared to insert a marker.
use super::{
    wait_modifiers, NativeResult, BUSY_CLIPBOARD, EMPTY_SELECTION, FOCUS_CHANGED, MAX_SNAPSHOT,
    RESTORE_FAILED, UNSUPPORTED_CLIPBOARD,
};
use std::{
    mem, ptr, thread,
    time::{Duration, Instant},
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::{GlobalFree, HGLOBAL, HWND},
        System::{
            DataExchange::{
                CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
                GetClipboardFormatNameW, GetClipboardOwner, GetClipboardSequenceNumber,
                IsClipboardFormatAvailable, OpenClipboard, SetClipboardData,
            },
            Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE},
        },
        UI::{
            Input::KeyboardAndMouse::{
                GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
                KEYEVENTF_KEYUP, VK_C, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
            },
            WindowsAndMessaging::{
                CreateWindowExW, DestroyWindow, GetClassNameW, GetForegroundWindow,
                GetWindowThreadProcessId, HWND_MESSAGE,
            },
        },
    },
};

// The corresponding Win32 constants otherwise bring the entire OLE module.
const CF_TEXT: u32 = 1;
const CF_BITMAP: u32 = 2;
const CF_OEMTEXT: u32 = 7;
const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;
const CF_HDROP: u32 = 15;
const CF_LOCALE: u32 = 16;
const CF_DIBV5: u32 = 17;

pub(super) fn foreground() -> usize {
    // Only identify the foreground HWND; no window titles or text are read.
    unsafe { GetForegroundWindow() as usize }
}

fn same_focus(target: usize) -> NativeResult<()> {
    if target == 0 || foreground() != target {
        return Err(FOCUS_CHANGED);
    }
    Ok(())
}

fn pid(hwnd: HWND) -> u32 {
    let mut id = 0;
    // SAFETY: id is valid stack storage; a missing HWND leaves it zero.
    unsafe { GetWindowThreadProcessId(hwnd, &mut id) };
    id
}

struct Owner(HWND);

impl Owner {
    fn new() -> NativeResult<Self> {
        // SAFETY: system class, no custom window procedure. A message-only
        // HWND is required: EmptyClipboard after OpenClipboard(NULL) makes
        // SetClipboardData fail. It is created/destroyed on the same worker.
        let window = unsafe {
            CreateWindowExW(
                0,
                w!("STATIC"),
                ptr::null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null(),
            )
        };
        if window.is_null() {
            Err(BUSY_CLIPBOARD)
        } else {
            Ok(Self(window))
        }
    }

    fn open(&self) -> NativeResult<Open<'_>> {
        for _ in 0..35 {
            // SAFETY: self owns the live message-only window.
            if unsafe { OpenClipboard(self.0) } != 0 {
                return Ok(Open(self));
            }
            thread::sleep(Duration::from_millis(12));
        }
        Err(BUSY_CLIPBOARD)
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.0) };
    }
}

// Holds an exclusive clipboard lock for a short read or restore, never
// while sending Ctrl+C or waiting for the source application.
struct Open<'a>(#[allow(dead_code)] &'a Owner);

impl Drop for Open<'_> {
    fn drop(&mut self) {
        unsafe { CloseClipboard() };
    }
}

// Own only memory we explicitly allocated. Successful SetClipboardData moves
// a handle to the OS and clears the value here.
struct Saved(u32, HGLOBAL);
impl Drop for Saved {
    fn drop(&mut self) {
        if !self.1.is_null() {
            unsafe { GlobalFree(self.1) };
        }
    }
}

fn supported(format: u32) -> bool {
    match format {
        CF_TEXT | CF_OEMTEXT | CF_DIB | CF_UNICODETEXT | CF_HDROP | CF_LOCALE | CF_DIBV5 => true,
        // Registered textual formats are HGLOBALs; do not try to copy unknown
        // handles, OLE pointers or private data as byte buffers.
        0xc000..=0xffff => {
            let mut name = [0u16; 256];
            // SAFETY: the UTF-16 buffer and length match.
            let n =
                unsafe { GetClipboardFormatNameW(format, name.as_mut_ptr(), name.len() as i32) };
            n > 0
                && matches!(
                    String::from_utf16_lossy(&name[..n as usize]).as_str(),
                    "HTML Format"
                        | "Rich Text Format"
                        | "Rich Text Format Without Objects"
                        | "CSV"
                        | "UTF8_STRING"
                        | "text/html"
                        | "text/plain"
                        | "PNG"
                )
        }
        _ => false,
    }
}

impl Open<'_> {
    fn snapshot(&self) -> NativeResult<Vec<Saved>> {
        let mut result = Vec::new();
        let mut format = 0;
        let mut budget = MAX_SNAPSHOT;
        // SAFETY: this guard holds the clipboard throughout. Only plain
        // HGLOBAL formats are accessed, and a lock lives through each copy.
        unsafe {
            loop {
                format = EnumClipboardFormats(format);
                if format == 0 {
                    break;
                }
                if format == CF_BITMAP
                    && (IsClipboardFormatAvailable(CF_DIB) != 0
                        || IsClipboardFormatAvailable(CF_DIBV5) != 0)
                {
                    continue; // Win32 synthesizes CF_BITMAP from the saved DIB.
                }
                if !supported(format) {
                    return Err(UNSUPPORTED_CLIPBOARD);
                }
                let source = GetClipboardData(format);
                if source.is_null() {
                    return Err(UNSUPPORTED_CLIPBOARD);
                }
                let bytes = GlobalSize(source);
                if bytes == 0 {
                    return Err(UNSUPPORTED_CLIPBOARD);
                }
                budget = budget.checked_sub(bytes).ok_or(UNSUPPORTED_CLIPBOARD)?;
                let saved = Saved(format, GlobalAlloc(GMEM_MOVEABLE, bytes));
                if saved.1.is_null() {
                    return Err(UNSUPPORTED_CLIPBOARD);
                }
                let original = GlobalLock(source).cast::<u8>();
                if original.is_null() {
                    return Err(UNSUPPORTED_CLIPBOARD);
                }
                let dest = GlobalLock(saved.1).cast::<u8>();
                if dest.is_null() {
                    GlobalUnlock(source);
                    return Err(UNSUPPORTED_CLIPBOARD);
                }
                ptr::copy_nonoverlapping(original, dest, bytes);
                GlobalUnlock(saved.1);
                GlobalUnlock(source);
                result.push(saved);
            }
        }
        Ok(result)
    }

    fn read(&self) -> NativeResult<String> {
        // SAFETY: CF_UNICODETEXT is UTF-16 in a global memory block.
        // Bound the scan by GlobalSize, not by an assumed NUL terminator.
        unsafe {
            let block = GetClipboardData(CF_UNICODETEXT);
            if block.is_null() {
                return Err(EMPTY_SELECTION);
            }
            let bytes = GlobalSize(block);
            if !(2..=MAX_SNAPSHOT).contains(&bytes) || !bytes.is_multiple_of(2) {
                return Err(EMPTY_SELECTION);
            }
            let start = GlobalLock(block).cast::<u16>();
            if start.is_null() {
                return Err(EMPTY_SELECTION);
            }
            let data = std::slice::from_raw_parts(start, bytes / 2);
            let text = data
                .iter()
                .position(|unit| *unit == 0)
                .and_then(|end| String::from_utf16(&data[..end]).ok());
            GlobalUnlock(block);
            text.ok_or(EMPTY_SELECTION)
        }
    }

    fn restore(&self, mut backup: Vec<Saved>) -> NativeResult<()> {
        // SAFETY: the clipboard is locked by our HWND. All saved handles
        // are unlocked movable blocks. Keep restoring other formats on failure.
        let mut success = true;
        unsafe {
            if EmptyClipboard() == 0 {
                return Err(RESTORE_FAILED);
            }
            for saved in &mut backup {
                if SetClipboardData(saved.0, saved.1).is_null() {
                    success = false;
                } else {
                    saved.1 = ptr::null_mut();
                }
            }
        }
        if success {
            Ok(())
        } else {
            Err(RESTORE_FAILED)
        }
    }
}

fn ctrl_c() -> NativeResult<()> {
    let key = |w_vk, flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: w_vk,
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    let keys = [
        key(VK_CONTROL, 0),
        key(VK_C, 0),
        key(VK_C, KEYEVENTF_KEYUP),
        key(VK_CONTROL, KEYEVENTF_KEYUP),
    ];
    // SAFETY: the array is live for SendInput and contains exactly the
    // declared number of initialized INPUT structures.
    let size = mem::size_of::<INPUT>() as i32;
    let sent = unsafe { SendInput(keys.len() as u32, keys.as_ptr(), size) };
    if sent != keys.len() as u32 {
        if sent > 0 {
            let release = if sent == 2 { &keys[2..] } else { &keys[3..] };
            unsafe { SendInput(release.len() as u32, release.as_ptr(), size) };
        }
        return Err("Windows не разрешила копирование из этого окна. Вставьте текст вручную.");
    }
    Ok(())
}

pub(super) fn selection(target: usize) -> NativeResult<String> {
    wait_modifiers(|| {
        // Only the five modifiers, never an ordinary key or keyboard stream.
        Ok([VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN]
            .iter()
            .any(|key| unsafe { GetAsyncKeyState(*key as i32) } < 0))
    })?;
    same_focus(target)?;
    let hwnd = target as HWND;
    let mut class = [0u16; 256];
    let n = unsafe { GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32) };
    if n <= 0 {
        return Err(FOCUS_CHANGED);
    }
    if matches!(
        String::from_utf16_lossy(&class[..n as usize]).as_str(),
        "ConsoleWindowClass" | "CASCADIA_HOSTING_WINDOW_CLASS" | "mintty"
    ) {
        // Ctrl+C may interrupt a running process in a terminal.
        return Err("В терминале скопируйте выделение вручную, чтобы не прервать команду.");
    }
    let owner = Owner::new()?;
    let origin = pid(hwnd);
    let (backup, old_sequence) = {
        let clipboard = owner.open()?;
        let saved = clipboard.snapshot()?;
        (saved, unsafe { GetClipboardSequenceNumber() })
    };
    same_focus(target)?;
    if unsafe { GetClipboardSequenceNumber() } != old_sequence {
        return Err(BUSY_CLIPBOARD);
    }
    ctrl_c()?;
    let until = Instant::now() + Duration::from_millis(950);
    while unsafe { GetClipboardSequenceNumber() } == old_sequence {
        if Instant::now() >= until {
            return Err(EMPTY_SELECTION);
        }
        thread::sleep(Duration::from_millis(15));
    }
    let clipboard = owner.open()?;
    let source = pid(unsafe { GetClipboardOwner() });
    if origin == 0 || (source != 0 && source != origin) {
        // A concurrent copy from another application takes precedence.
        return Err(BUSY_CLIPBOARD);
    }
    let selected = clipboard.read();
    clipboard.restore(backup)?;
    same_focus(target)?;
    selected
}
