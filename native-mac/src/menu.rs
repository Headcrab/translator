//! Real NSMenu responder chain for platform keyboard shortcuts, Services,
//! text editing and the standard About panel.
use crate::{widgets::ns, Action as A, Delegate};
use objc2::{
    rc::Retained as R,
    runtime::{AnyObject, Sel},
    sel, AnyThread, MainThreadOnly,
};
use objc2_app_kit::*;
use objc2_foundation::{
    MainThreadMarker, NSAttributedString, NSBundle, NSDictionary, NSString, NSURL,
};
use translator_native::{NAME, REPOSITORY, VERSION};

fn submenu(top: &NSMenu, title: &str) -> R<NSMenu> {
    let m = top.mtm();
    let item = NSMenuItem::new(m);
    let menu = NSMenu::initWithTitle(NSMenu::alloc(m), &ns(title));
    item.setTitle(&ns(title));
    item.setSubmenu(Some(&menu));
    top.addItem(&item);
    menu
}

pub fn install(d: &Delegate) {
    use NSEventModifierFlags as Flags;
    let m = d.mtm();
    let app = NSApplication::sharedApplication(m);
    let top = NSMenu::new(m);
    let sep = |menu: &NSMenu| menu.addItem(&NSMenuItem::separatorItem(m));
    let standard = |menu: &NSMenu, title: &str, key: &str, selector: Sel| {
        // SAFETY: all supplied selectors are standard one-argument Cocoa actions.
        unsafe { menu.addItemWithTitle_action_keyEquivalent(&ns(title), Some(selector), &ns(key)) }
    };
    let item = |menu: &NSMenu, title: &str, key: &str, action: A| {
        let it = standard(menu, title, key, sel!(onCommand:));
        it.setTag(action as isize);
        // SAFETY: AppKit's main delegate outlives these menu items.
        unsafe { it.setTarget(Some(d)) };
        it
    };
    let main = submenu(&top, NAME);
    item(&main, "О программе Translator Rust", "", A::About);
    sep(&main);
    item(&main, "Настройки…", ",", A::Prefs);
    sep(&main);
    app.setServicesMenu(Some(&submenu(&main, "Службы")));
    sep(&main);
    standard(&main, "Скрыть Translator Rust", "h", sel!(hide:));
    standard(&main, "Скрыть остальные", "h", sel!(hideOtherApplications:))
        .setKeyEquivalentModifierMask(Flags::Command | Flags::Option);
    standard(&main, "Показать все", "", sel!(unhideAllApplications:));
    sep(&main);
    standard(&main, "Завершить Translator Rust", "q", sel!(terminate:));

    let edit = submenu(&top, "Правка");
    standard(&edit, "Отменить", "z", sel!(undo:));
    standard(&edit, "Повторить", "z", sel!(redo:))
        .setKeyEquivalentModifierMask(Flags::Command | Flags::Shift);
    sep(&edit);
    standard(&edit, "Вырезать", "x", sel!(cut:));
    standard(&edit, "Скопировать", "c", sel!(copy:));
    standard(&edit, "Вставить", "v", sel!(paste:));
    standard(&edit, "Удалить", "", sel!(delete:));
    standard(&edit, "Выбрать всё", "a", sel!(selectAll:));
    sep(&edit);
    standard(&edit, "Найти…", "f", sel!(performTextFinderAction:)).setTag(1);
    standard(&edit, "Найти далее", "g", sel!(performTextFinderAction:)).setTag(2);

    let text = submenu(&top, "Перевод");
    item(&text, "Перевести или остановить", "\r", A::Translate);
    item(&text, "Скопировать перевод", "c", A::Copy)
        .setKeyEquivalentModifierMask(Flags::Command | Flags::Shift);
    item(&text, "Скопировать и скрыть", "y", A::CopyHide)
        .setKeyEquivalentModifierMask(Flags::Command | Flags::Shift);
    item(&text, "Очистить", "k", A::Clear);
    sep(&text);
    item(&text, "Увеличить текст", "+", A::Larger);
    item(&text, "Уменьшить текст", "-", A::Smaller);
    item(&text, "Исходный размер", "0", A::DefaultSize);

    let windows = submenu(&top, "Окно");
    standard(&windows, "Закрыть", "w", sel!(performClose:));
    standard(&windows, "Свернуть", "m", sel!(performMiniaturize:));
    standard(&windows, "Изменить масштаб", "", sel!(performZoom:));
    sep(&windows);
    item(&windows, "Показать переводчик", "1", A::Open);
    app.setWindowsMenu(Some(&windows));
    let help = submenu(&top, "Справка");
    item(&help, "Проект на GitHub…", "", A::GitHub);
    app.setHelpMenu(Some(&help));
    app.setMainMenu(Some(&top));
}

fn about_options() -> R<NSDictionary<NSString, AnyObject>> {
    let installed = NSBundle::mainBundle()
        .objectForInfoDictionaryKey(&ns("CFBundleShortVersionString"))
        .and_then(|v| v.downcast::<NSString>().ok())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| ns(VERSION));
    let repo = ns(REPOSITORY);
    let link = NSURL::URLWithString(&repo).expect("fixed HTTPS repository address");
    let color = NSColor::linkColor();
    let name = ns(NAME);
    // SAFETY: the documented values for the attributes below are a URL and
    // NSColor. The panel consumes NSString name/version and attributed credits.
    unsafe {
        let attrs = NSDictionary::<NSString, AnyObject>::from_slices(
            &[NSLinkAttributeName, NSForegroundColorAttributeName],
            &[&link, &color],
        );
        let credits = NSAttributedString::initWithString_attributes(
            NSAttributedString::alloc(),
            &ns("GitHub · Headcrab/translator"),
            Some(&attrs),
        );
        let opts = NSDictionary::<NSString, AnyObject>::from_slices(
            &[
                NSAboutPanelOptionApplicationName,
                NSAboutPanelOptionApplicationVersion,
                NSAboutPanelOptionCredits,
            ],
            &[&name, &installed, &credits],
        );
        opts
    }
}
pub fn github() -> bool {
    NSURL::URLWithString(&ns(REPOSITORY))
        .is_some_and(|u| NSWorkspace::sharedWorkspace().openURL(&u))
}

pub fn about(m: MainThreadMarker) {
    let options = about_options();
    // SAFETY: the dictionary is built with the documented strongly typed options.
    unsafe {
        NSApplication::sharedApplication(m).orderFrontStandardAboutPanelWithOptions(&options);
    }
}

pub fn test_about() -> Result<(), String> {
    let opts = about_options();
    // SAFETY: immutable AppKit keys, nonempty credits, nil effective-range pointer.
    unsafe {
        let version = opts
            .objectForKey(NSAboutPanelOptionApplicationVersion)
            .and_then(|v| v.downcast::<NSString>().ok())
            .ok_or("No installed version")?;
        let credits = opts
            .objectForKey(NSAboutPanelOptionCredits)
            .and_then(|v| v.downcast::<NSAttributedString>().ok())
            .ok_or("No attributed credits")?;
        if credits.length() == 0 || version.to_string() != VERSION {
            return Err("Invalid About version or credits".into());
        }
        let url = credits
            .attribute_atIndex_effectiveRange(NSLinkAttributeName, 0, std::ptr::null_mut())
            .and_then(|v| v.downcast::<NSURL>().ok())
            .and_then(|u| u.absoluteString())
            .ok_or("Missing GitHub link")?;
        if url.to_string() != REPOSITORY {
            return Err("Incorrect GitHub link".into());
        }
    }
    Ok(())
}
