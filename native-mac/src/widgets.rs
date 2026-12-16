//! AppKit constructors. Every control is owned by a window hierarchy, and its
//! non-retained target is the application delegate, retained for the entire run.
use crate::{Action, Delegate};
use objc2::{rc::Retained as R, runtime::ProtocolObject, sel, MainThreadOnly};
use objc2_app_kit::*;
use objc2_foundation::{MainThreadMarker as M, NSPoint, NSRect, NSSize, NSString};
use translator_native::{
    config::{Geometry, Settings},
    llm, Controller,
};

pub fn ns(value: &str) -> R<NSString> {
    NSString::from_str(value)
}
pub fn rect(x: f64, y: f64, w: f64, h: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
}
pub type Mask = NSAutoresizingMaskOptions;
pub const TOP: Mask = Mask::ViewMinYMargin;
pub const RIGHT: Mask = Mask::ViewMinXMargin;
pub const BOTTOM: Mask = Mask::ViewMaxYMargin;
pub const WIDTH: Mask = Mask::ViewWidthSizable;
pub const FILL: Mask = WIDTH.union(Mask::ViewHeightSizable);

/// Coordinates from the top of a regular, non-flipped NSView.
pub fn put(parent: &NSView, child: &NSView, x: f64, y: f64, w: f64, h: f64, resize: Mask) {
    child.setFrame(rect(x, parent.bounds().size.height - y - h, w, h));
    child.setAutoresizingMask(resize);
    parent.addSubview(child);
}

pub fn window(d: &Delegate, title: &str, g: &Geometry, min: (f64, f64)) -> R<NSWindow> {
    let m = d.mtm();
    let visible = NSScreen::mainScreen(m)
        .map(|s| s.visibleFrame())
        .unwrap_or_else(|| rect(0., 0., 1440., 900.));
    let width = (g.width as f64).min(visible.size.width).max(min.0);
    let height = (g.height as f64).min(visible.size.height - 32.).max(min.1);
    // SAFETY: Arc-independent NSWindow ownership; do not auto-release on close.
    let win = unsafe {
        let w = NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(m),
            rect(0., 0., width, height),
            NSWindowStyleMask::Titled
                | NSWindowStyleMask::Closable
                | NSWindowStyleMask::Miniaturizable
                | NSWindowStyleMask::Resizable,
            NSBackingStoreType::Buffered,
            false,
        );
        w.setReleasedWhenClosed(false);
        w
    };
    win.setContentMinSize(NSSize::new(min.0, min.1));
    win.setTitle(&ns(title));
    win.setTabbingMode(NSWindowTabbingMode::Disallowed);
    win.setDelegate(Some(ProtocolObject::from_ref(d)));
    win.center();
    // The cross-platform format uses the upper left of the primary display.
    let top = NSScreen::screens(m)
        .firstObject()
        .map(|s| s.frame().size.height)
        .unwrap_or(visible.size.height);
    let p = NSPoint::new(g.x as f64, top - g.y as f64);
    let frame = win.frame().size;
    if NSScreen::screens(m).iter().any(|s| {
        let v = s.visibleFrame();
        p.x >= v.origin.x
            && p.y <= v.origin.y + v.size.height
            && p.x + frame.width <= v.origin.x + v.size.width
            && p.y - frame.height >= v.origin.y
    }) {
        win.setFrameTopLeftPoint(p);
    }
    win
}

pub fn geometry(w: &NSWindow) -> Geometry {
    let top = NSScreen::screens(w.mtm())
        .firstObject()
        .map(|s| s.frame().size.height)
        .unwrap_or(900.);
    let frame = w.frame();
    let size = w.contentView().expect("content view").bounds().size;
    Geometry {
        x: frame.origin.x.round() as i32,
        y: (top - frame.origin.y - frame.size.height).round() as i32,
        width: size.width.round() as i32,
        height: size.height.round() as i32,
    }
}

pub fn show(w: &NSWindow) {
    let app = NSApplication::sharedApplication(w.mtm());
    // Available on the full macOS 11+ support range, including pre-Sonoma.
    #[allow(deprecated)]
    app.activateIgnoringOtherApps(true);
    if w.isMiniaturized() {
        w.deminiaturize(None);
    }
    w.makeKeyAndOrderFront(None);
}

pub fn label(parent: &NSView, title: &str, x: f64, y: f64, w: f64, mask: Mask) -> R<NSTextField> {
    let f = NSTextField::labelWithString(&ns(title), parent.mtm());
    f.setUsesSingleLineMode(true);
    put(parent, &f, x, y, w, 19., mask);
    f
}
pub fn caption(parent: &NSView, title: &str, x: f64, y: f64, w: f64, mask: Mask) -> R<NSTextField> {
    let f = label(parent, title, x, y, w, mask);
    f.setTextColor(Some(&NSColor::secondaryLabelColor()));
    f.setFont(Some(&NSFont::systemFontOfSize(12.)));
    f
}
pub fn heading(parent: &NSView, title: &str, x: f64, y: f64, w: f64) {
    label(parent, title, x, y, w, TOP).setFont(Some(&NSFont::boldSystemFontOfSize(13.)));
}
pub fn hint(
    parent: &NSView,
    value: &str,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    mask: Mask,
) -> R<NSTextField> {
    let f = NSTextField::wrappingLabelWithString(&ns(value), parent.mtm());
    f.setFont(Some(&NSFont::systemFontOfSize(12.)));
    f.setTextColor(Some(&NSColor::secondaryLabelColor()));
    put(parent, &f, x, y, w, h, mask);
    f
}
pub fn field(parent: &NSView, name: &str, x: f64, y: f64, w: f64, mask: Mask) -> R<NSTextField> {
    let f = NSTextField::textFieldWithString(&ns(""), parent.mtm());
    f.setUsesSingleLineMode(true);
    f.setAccessibilityLabel(Some(&ns(name)));
    f.setPlaceholderString(Some(&ns(name)));
    put(parent, &f, x, y, w, 23., mask);
    f
}

pub fn bind(view: &NSControl, d: &Delegate, action: Action) {
    view.setTag(action as isize);
    // SAFETY: The target outlives all views and implements onCommand:.
    unsafe {
        view.setTarget(Some(d));
        view.setAction(Some(sel!(onCommand:)));
    }
}
pub fn button(d: &Delegate, title: &str, action: Action) -> R<NSButton> {
    // SAFETY: no target or selector until bind() provides the delegate pair.
    let b = unsafe { NSButton::buttonWithTitle_target_action(&ns(title), None, None, d.mtm()) };
    bind(&b, d, action);
    b
}
pub fn check(parent: &NSView, title: &str, x: f64, y: f64, w: f64) -> R<NSButton> {
    // SAFETY: This state-only checkbox has no action or external target.
    let b =
        unsafe { NSButton::checkboxWithTitle_target_action(&ns(title), None, None, parent.mtm()) };
    put(parent, &b, x, y, w, 22., TOP);
    b
}
pub fn popup(parent: &NSView, name: &str, x: f64, y: f64, w: f64, mask: Mask) -> R<NSPopUpButton> {
    let b = NSPopUpButton::initWithFrame_pullsDown(
        NSPopUpButton::alloc(parent.mtm()),
        NSRect::default(),
        false,
    );
    b.setAccessibilityLabel(Some(&ns(name)));
    put(parent, &b, x, y, w, 27., mask);
    b
}
pub fn items<I, T>(menu: &NSPopUpButton, values: I, selected: usize)
where
    I: IntoIterator<Item = T>,
    T: AsRef<str>,
{
    menu.removeAllItems();
    // NSPopUpButton coalesces duplicate item titles. Add unique placeholders
    // before assigning the visible label so indices remain stable on import.
    for (i, label) in values.into_iter().enumerate() {
        menu.addItemWithTitle(&ns(&format!("\u{2063}#{}", i)));
        if let Some(item) = menu.itemAtIndex(i as isize) {
            item.setTitle(&ns(label.as_ref()));
        }
    }
    if menu.numberOfItems() > 0 {
        menu.selectItemAtIndex((selected as isize).min(menu.numberOfItems() - 1));
    }
}
pub fn pick(menu: &NSPopUpButton) -> usize {
    menu.indexOfSelectedItem().max(0) as usize
}
pub fn picked(menu: &NSPopUpButton) -> String {
    menu.titleOfSelectedItem()
        .map(|x| x.to_string())
        .unwrap_or_default()
}

pub fn editor(parent: &NSView, name: &str, frame: NSRect, editable: bool) -> R<NSTextView> {
    let scroll = NSTextView::scrollableTextView(parent.mtm());
    let edit = scroll
        .documentView()
        .and_then(|v| v.downcast::<NSTextView>().ok())
        .expect("AppKit text view");
    edit.setRichText(false);
    edit.setImportsGraphics(false);
    edit.setEditable(editable);
    edit.setSelectable(true);
    edit.setAllowsUndo(editable);
    edit.setUsesFontPanel(false);
    edit.setUsesFindBar(true);
    edit.setTextContainerInset(NSSize::new(10., 12.));
    edit.setAutomaticQuoteSubstitutionEnabled(false);
    edit.setAutomaticDashSubstitutionEnabled(false);
    edit.setAutomaticTextReplacementEnabled(false);
    edit.setAutomaticSpellingCorrectionEnabled(false);
    edit.setContinuousSpellCheckingEnabled(false);
    edit.setAccessibilityLabel(Some(&ns(name)));
    edit.setFont(Some(&NSFont::systemFontOfSize(14.)));
    scroll.setBorderType(NSBorderType::BezelBorder);
    scroll.setHasVerticalScroller(true);
    scroll.setHasHorizontalScroller(false);
    scroll.setAutohidesScrollers(true);
    put(
        parent,
        &scroll,
        frame.origin.x,
        frame.origin.y,
        frame.size.width,
        frame.size.height,
        FILL,
    );
    edit
}

pub fn update_status(label: &NSTextField, message: &str, error: bool) {
    let text = ns(message);
    label.setStringValue(&text);
    label.setToolTip(Some(&text));
    let color = if error {
        NSColor::systemRedColor()
    } else {
        NSColor::secondaryLabelColor()
    };
    label.setTextColor(Some(&color));
}

pub fn confirm(m: M, title: &str, message: &str, action: &str) -> bool {
    let alert = NSAlert::new(m);
    alert.setMessageText(&ns(title));
    alert.setInformativeText(&ns(message));
    alert.addButtonWithTitle(&ns("Отмена"));
    alert.addButtonWithTitle(&ns(action));
    alert.runModal() == 1001
}

pub fn warn(m: M, title: &str, message: &str) {
    let alert = NSAlert::new(m);
    alert.setMessageText(&ns(title));
    alert.setInformativeText(&ns(message));
    alert.addButtonWithTitle(&ns("ОК"));
    alert.runModal();
}

pub fn authorize(
    m: M,
    c: &mut Controller,
    model: &llm::Model,
    catalog: bool,
    new_env: bool,
) -> Result<(), String> {
    if !new_env && !c.needs_consent(model) {
        return Ok(());
    }
    let what = match (catalog, model.access_token.is_empty()) {
        (true, true) => "запрос каталога без ключа",
        (true, false) => "запрос каталога и ключ API",
        (false, true) => "текст для перевода",
        (false, false) => "текст и ключ API",
    };
    let extra = if new_env {
        "\nВыбрана другая переменная с ключом."
    } else {
        ""
    };
    let msg=format!("{}\nБудут отправлены: {what}.{extra}\nПодтверждайте только знакомый адрес. Разрешение действует до смены профиля или перезапуска.",Controller::connection_label(model));
    if !confirm(m, "Разрешить нестандартное подключение?", &msg, "Разрешить")
    {
        return Err("Запрос отменён. Данные не отправлены.".into());
    }
    c.approve(model);
    Ok(())
}

pub fn model_labels(settings: &Settings) -> Vec<String> {
    settings
        .models
        .available
        .iter()
        .map(|x| format!("{} · {}", x.provider, x.model_name))
        .collect()
}
