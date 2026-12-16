//! macOS: prefer the focused control's Accessibility selection. For controls
//! without AXSelectedText use one Cmd+C, preserving the pasteboard's items,
//! including their HTML/RTF representations, when safe.
use super::{
    wait_modifiers, NativeResult, BUSY_CLIPBOARD, EMPTY_SELECTION, FOCUS_CHANGED, MAX_SNAPSHOT,
    RESTORE_FAILED, UNSUPPORTED_CLIPBOARD,
};
use objc2::{
    rc::{autoreleasepool, Retained},
    runtime::ProtocolObject,
};
use objc2_app_kit::{
    NSPasteboard, NSPasteboardItem, NSPasteboardTypeString, NSPasteboardWriting, NSWorkspace,
};
use objc2_foundation::{NSArray, NSString};
use std::{
    ffi::c_void,
    ptr, thread,
    time::{Duration, Instant},
};

type Ref = *const c_void;
type PasteItem = Retained<ProtocolObject<dyn NSPasteboardWriting>>;

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> u8;
    fn AXUIElementCreateSystemWide() -> Ref;
    fn AXUIElementCopyAttributeValue(element: Ref, name: Ref, out: *mut Ref) -> i32;
    fn AXUIElementGetTypeID() -> usize;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(value: Ref);
    fn CFGetTypeID(value: Ref) -> usize;
    fn CFStringGetTypeID() -> usize;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventSourceFlagsState(state: i32) -> u64;
    fn CGEventCreateKeyboardEvent(source: Ref, key: u16, down: bool) -> Ref;
    fn CGEventSetFlags(event: Ref, flags: u64);
    fn CGEventPost(tap: u32, event: Ref);
}

// Owned, non-null CF values following Apple's Create/Copy rule.
struct Owned(Ref);
impl Owned {
    fn from_created(value: Ref) -> Option<Self> {
        (!value.is_null()).then_some(Self(value))
    }

    fn attribute(&self, key: &str) -> Option<Self> {
        let name = NSString::from_str(key);
        let mut result = ptr::null();
        // SAFETY: self is a live AXUIElement, NSString is toll-free bridged
        // to CFString, and result is valid storage for a +1 CF reference.
        let status = unsafe {
            AXUIElementCopyAttributeValue(self.0, ptr::from_ref(&*name).cast(), &mut result)
        };
        if status != 0 {
            return None;
        }
        Self::from_created(result)
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: each non-null Create/Copy result is released exactly once.
        unsafe { CFRelease(self.0) };
    }
}

pub(super) fn foreground() -> i32 {
    NSWorkspace::sharedWorkspace()
        .frontmostApplication()
        .map_or(-1, |app| app.processIdentifier())
}

fn accessibility_text() -> Option<String> {
    // SAFETY: checked CF type IDs before treating values as an AXUIElement or
    // a toll-free bridged NSString. All owned references outlive each borrow.
    unsafe {
        let system = Owned::from_created(AXUIElementCreateSystemWide())?;
        let focused = system.attribute("AXFocusedUIElement")?;
        if CFGetTypeID(focused.0) != AXUIElementGetTypeID() {
            return None;
        }
        let value = focused.attribute("AXSelectedText")?;
        if CFGetTypeID(value.0) != CFStringGetTypeID() {
            return None;
        }
        Some((&*value.0.cast::<NSString>()).to_string())
    }
}

fn snapshot(board: &NSPasteboard) -> NativeResult<Vec<PasteItem>> {
    let mut result = Vec::new();
    let mut remaining = MAX_SNAPSHOT;
    let old = board.pasteboardItems().ok_or(UNSUPPORTED_CLIPBOARD)?;
    for item in old.iter() {
        let copy = NSPasteboardItem::new();
        let types = item.types();
        if types.is_empty() {
            return Err(UNSUPPORTED_CLIPBOARD);
        }
        for format in types.iter() {
            // Avoid replaying sensitive or promised data as regular content.
            if matches!(
                format.to_string().as_str(),
                "org.nspasteboard.ConcealedType"
                    | "org.nspasteboard.TransientType"
                    | "com.apple.pasteboard.promised-file-url"
            ) {
                return Err(UNSUPPORTED_CLIPBOARD);
            }
            let data = item.dataForType(&format).ok_or(UNSUPPORTED_CLIPBOARD)?;
            remaining = remaining
                .checked_sub(data.len())
                .ok_or(UNSUPPORTED_CLIPBOARD)?;
            if !copy.setData_forType(&data, &format) {
                return Err(UNSUPPORTED_CLIPBOARD);
            }
        }
        result.push(ProtocolObject::from_retained(copy));
    }
    Ok(result)
}

fn cmd_c() -> NativeResult<()> {
    const COMMAND: u64 = 1 << 20;
    const ANSI_C: u16 = 8;
    // SAFETY: a null source requests standard system events. Both events
    // are allocated and checked before posting; no event tap is installed.
    unsafe {
        let down = Owned::from_created(CGEventCreateKeyboardEvent(ptr::null(), ANSI_C, true))
            .ok_or(EMPTY_SELECTION)?;
        let up = Owned::from_created(CGEventCreateKeyboardEvent(ptr::null(), ANSI_C, false))
            .ok_or(EMPTY_SELECTION)?;
        for key in [&down, &up] {
            CGEventSetFlags(key.0, COMMAND);
            CGEventPost(0, key.0);
        }
    }
    Ok(())
}

fn keep_focus(pid: i32) -> NativeResult<()> {
    if pid > 0 && pid == foreground() {
        Ok(())
    } else {
        Err(FOCUS_CHANGED)
    }
}

fn copy_selection(pid: i32) -> NativeResult<String> {
    let board = NSPasteboard::generalPasteboard();
    let previous = board.changeCount();
    let saved = snapshot(&board)?;
    if board.changeCount() != previous {
        return Err(BUSY_CLIPBOARD);
    }
    keep_focus(pid)?;
    cmd_c()?;
    let until = Instant::now() + Duration::from_millis(900);
    let change = loop {
        if Instant::now() >= until {
            return Err(EMPTY_SELECTION);
        }
        thread::sleep(Duration::from_millis(20));
        keep_focus(pid)?;
        let count = board.changeCount();
        if count != previous {
            break count;
        }
    };
    // Give the source app a chance to finish populating an item after clear.
    thread::sleep(Duration::from_millis(60));
    keep_focus(pid)?;
    if board.changeCount() != change {
        return Err(BUSY_CLIPBOARD);
    }
    // SAFETY: standard constant provided by the linked AppKit framework.
    let text = board
        .stringForType(unsafe { NSPasteboardTypeString })
        .map(|s| s.to_string())
        .ok_or(EMPTY_SELECTION);
    // Another copy wins; do not overwrite a later clipboard.
    if board.changeCount() != change {
        return Err(BUSY_CLIPBOARD);
    }
    let to_restore = NSArray::from_retained_slice(&saved);
    board.clearContents();
    if !saved.is_empty() && !board.writeObjects(&to_restore) {
        return Err(RESTORE_FAILED);
    }
    text
}

pub(super) fn selection(pid: i32) -> NativeResult<String> {
    autoreleasepool(|_| {
        // Do not prompt or request access automatically. The user can still
        // use ordinary paste if the permission is intentionally withheld.
        if unsafe { AXIsProcessTrusted() } == 0 {
            return Err("Для чтения выделения откройте Системные настройки → Конфиденциальность и безопасность → Универсальный доступ. Или вставьте текст вручную.");
        }
        // Shift, Control, Option, Command. No ordinary key state is read.
        wait_modifiers(|| Ok(unsafe { CGEventSourceFlagsState(0) } & (0b1111 << 17) != 0))?;
        keep_focus(pid)?;
        if let Some(text) = accessibility_text() {
            keep_focus(pid)?;
            return Ok(text);
        }
        copy_selection(pid)
    })
}
