//! Optional on-device, network-free AppKit smoke run. Invoke the packaged
//! Contents/MacOS/translator-rs --ui-smoke while logged in to a Mac desktop.
//! Unlike a Controller unit test this goes through NSButton and NSMenu actions.
use crate::{menu, Action, Delegate};
use objc2::{DefinedClass, MainThreadOnly};
use objc2_app_kit::{NSApplication, NSMenu};
use std::time::{Duration, Instant};

pub(super) struct Smoke {
    clicked: bool,
    start: Instant,
}
impl Smoke {
    pub fn new() -> Self {
        Self {
            clicked: false,
            start: Instant::now(),
        }
    }
    fn menu(menu: &NSMenu, item: Action) -> Result<(), String> {
        let index = menu.indexOfItemWithTag(item as isize);
        if index < 0 {
            return Err(format!("Menu item not found: {item:?}"));
        }
        menu.performActionForItemAtIndex(index);
        Ok(())
    }
    pub fn advance(&mut self, d: &Delegate) -> Result<bool, String> {
        let app = NSApplication::sharedApplication(d.mtm());
        if self.start.elapsed() > Duration::from_secs(12) {
            return Err("AppKit test timed out".into());
        }
        if !self.clicked {
            let button = {
                let b = d.ivars().client.borrow();
                let c = b.as_ref().ok_or("App did not start")?;
                if !c.core.demo || c.desktop.is_some() {
                    return Err("Not in demo mode".into());
                }
                c.main.test_input()?
            };
            // SAFETY: nil is a valid sender for an existing NSButton. Release
            // the state borrow first so AppKit can call back into onCommand:.
            self.clicked = true;
            unsafe { button.performClick(None) };
            return Ok(false);
        }
        {
            let b = d.ivars().client.borrow();
            let c = b.as_ref().ok_or("Missing app")?;
            if c.core.is_busy() {
                return Ok(false);
            }
            if c.core.is_error {
                return Err(c.core.status.clone());
            }
            c.main.test_result(&c.core.translation)?;
        }
        let main = app
            .mainMenu()
            .and_then(|m| m.itemAtIndex(0))
            .and_then(|i| i.submenu())
            .ok_or("Missing application menu")?;
        Self::menu(&main, Action::Prefs)?;
        {
            let b = d.ivars().client.borrow();
            let p = b
                .as_ref()
                .and_then(|c| c.prefs.as_ref())
                .ok_or("No preferences window")?;
            p.test_pages()?;
        }
        d.with_client(|c| c.action(d, Action::SavePrefs));
        if d.ivars()
            .client
            .borrow()
            .as_ref()
            .is_none_or(|c| c.prefs.is_some() || !c.core.demo)
        {
            return Err("Preferences were not saved in memory".into());
        }
        menu::test_about()?;
        Self::menu(&main, Action::About)?;
        println!("UI_SMOKE_OK: AppKit input, action, demo output, 5 preference pages, in-memory save, About menu/version/URL");
        Ok(true)
    }
}
