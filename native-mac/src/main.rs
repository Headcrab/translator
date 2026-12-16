#![deny(unsafe_op_in_unsafe_fn)]
//! AppKit is the only macOS view and event system. Rust owns application state;
//! workers deliver results through the shared controller, never touching views.
mod main_window;
mod menu;
mod preferences;
mod smoke;
mod widgets;

use block2::RcBlock;
use main_window::MainWindow;
use objc2::{
    define_class, msg_send,
    rc::{autoreleasepool, Retained as R},
    runtime::{AnyObject, ProtocolObject},
    sel, DefinedClass, MainThreadOnly, Message,
};
use objc2_app_kit::*;
use objc2_foundation::{
    MainThreadMarker as M, NSDate, NSNotification, NSObject, NSObjectProtocol, NSTimer,
};
use preferences::Preferences;
use std::{
    cell::RefCell,
    ptr::NonNull,
    time::{Duration, Instant},
};
use translator_native::{
    desktop::{Desktop, DesktopEvent},
    icon_rgba, Controller, Event, Instance, VERSION,
};
use widgets::*;

macro_rules! commands {
    ($($n:ident),+ $(,)?) => {
        #[derive(Clone,Copy,Eq,PartialEq,Debug)]
        #[repr(isize)] enum Action { Ignored=0, $($n),+ }
        impl Action {
            fn from_tag(tag:isize) -> Self {
                $(if tag == Self::$n as isize {return Self::$n;})+
                Self::Ignored
            }
        }
    }
}
commands!(
    Open,
    About,
    GitHub,
    Prefs,
    Profile,
    Translate,
    Clear,
    Paste,
    Copy,
    CopyHide,
    Larger,
    Smaller,
    DefaultSize,
    Escape,
    SavePrefs,
    CancelPrefs,
    Page,
    Provider,
    Catalog,
    CatalogPick,
    Row,
    Add,
    Remove,
    Up,
    Down,
    Import,
    Export,
    FindCatalog,
    CancelCatalog
);

struct Translator {
    core: Controller,
    instance: Option<Instance>,
    desktop: Option<Desktop>,
    main: MainWindow,
    prefs: Option<Preferences>,
    next_raise: Instant,
    last_zoom: Instant,
    save_after: Option<Instant>,
}
impl Translator {
    fn new(d: &Delegate) -> Result<Option<Self>, String> {
        let demo = std::env::args().any(|x| x == "--demo" || x == "--ui-smoke");
        let mut core = Controller::load(demo)?;
        let mut desktop = None;
        let mut instance = None;
        if !demo {
            match Instance::acquire(&core.config.settings_path) {
                Ok(Some(lock)) => instance = Some(lock),
                Ok(None) => return Ok(None),
                Err(e) => return Err(format!("Не удалось открыть профиль: {e}")),
            }
            let (rgba, w, h) = icon_rgba();
            let mut bridge = Desktop::new(|| {}, rgba, w, h);
            let k = &core.config.settings.hotkey;
            if let Err(e) = bridge.set_hotkey(&k.modifiers, &k.key) {
                core.set_status(e, true);
            }
            desktop = Some(bridge);
        }
        let main = MainWindow::new(d, &core);
        if demo
            || !core.config.settings.behavior.start_minimized
            || !desktop.as_ref().is_some_and(Desktop::tray_available)
            || core.is_error
        {
            show(&main.window);
        }
        Ok(Some(Self {
            core,
            desktop,
            instance,
            main,
            prefs: None,
            next_raise: Instant::now(),
            last_zoom: Instant::now() - Duration::from_secs(1),
            save_after: None,
        }))
    }
    fn save_window(&mut self) {
        self.save_after = None;
        if !self.main.window.isMiniaturized()
            && !self
                .main
                .window
                .styleMask()
                .contains(NSWindowStyleMask::FullScreen)
        {
            self.core.config.settings.window = geometry(&self.main.window);
        }
        if let Err(e) = self.core.save_selection() {
            self.core.set_status(e, true);
            self.main.status(&self.core);
        }
    }
    fn hide(&mut self) {
        self.save_window();
        if self.desktop.as_ref().is_some_and(Desktop::tray_available) {
            self.main.window.orderOut(None)
        } else {
            self.main.window.miniaturize(None);
        }
    }
    fn prefs(&mut self, d: &Delegate) {
        if self.prefs.is_none() {
            let p = Preferences::new(d, &self.core);
            self.main.enable_choices(false);
            self.prefs = Some(p);
        }
        if let Some(p) = self.prefs.as_ref() {
            show(&p.window);
        }
    }
    fn drop_prefs(&mut self, force: bool) -> bool {
        if let Some(p) = self.prefs.as_ref() {
            if !force && !p.may_close() {
                return false;
            }
            self.core.cancel_catalog();
            p.window.orderOut(None);
            p.window.setDelegate(None);
        }
        self.prefs = None;
        self.main.enable_choices(!self.core.is_busy());
        true
    }
    fn action(&mut self, d: &Delegate, action: Action) {
        use Action::*;
        let m = d.mtm();
        match action {
            Ignored => return,
            About => return menu::about(m),
            GitHub => {
                if !menu::github() {
                    warn(
                        m,
                        "Не удалось открыть GitHub",
                        translator_native::REPOSITORY,
                    )
                }
                return;
            }
            Open => {
                show(&self.main.window);
                return;
            }
            Prefs => return self.prefs(d),
            CancelPrefs => {
                self.drop_prefs(false);
                return;
            }
            SavePrefs | Page | Provider | Catalog | CatalogPick | Row | Add | Remove | Up
            | Down | Import | Export | FindCatalog | CancelCatalog => {
                if let Some(p) = self.prefs.as_mut() {
                    match p.action(action, &mut self.core, self.desktop.as_mut()) {
                        Ok(saved) => {
                            if saved {
                                self.drop_prefs(true);
                                self.main.apply(&self.core);
                                show(&self.main.window);
                            }
                        }
                        Err(e) => {
                            p.error(&e);
                            return;
                        }
                    }
                }
            }
            Escape if self.prefs.as_ref().is_some_and(|p| p.window.isKeyWindow()) => {
                self.drop_prefs(false);
                return;
            }
            Escape => {
                if self.core.is_busy() {
                    self.core.cancel()
                } else {
                    self.hide();
                    return;
                }
            }
            _ if self.prefs.as_ref().is_some_and(|p| p.window.isKeyWindow()) => return,
            _ => match self.main.action(action, &mut self.core) {
                Ok(main_window::Effect::Hide) => self.hide(),
                Ok(main_window::Effect::Persist) => {
                    self.save_after = Some(Instant::now() + Duration::from_millis(360))
                }
                Ok(main_window::Effect::NoChange) => {}
                Err(e) => self.core.set_status(e, true),
            },
        }
        self.main.refresh(&self.core, self.prefs.is_none());
    }
    fn poll(&mut self, d: &Delegate) -> bool {
        let now = Instant::now();
        if now >= self.next_raise {
            self.next_raise = now + Duration::from_millis(500);
            if self.instance.as_mut().is_some_and(Instance::take_raise) {
                show(&self.main.window);
            }
        }
        if self.save_after.is_some_and(|t| now >= t) {
            self.save_window();
        }
        let signals = self.desktop.as_mut().map(Desktop::poll).unwrap_or_default();
        for evt in signals {
            match evt {
                DesktopEvent::Open => show(&self.main.window),
                DesktopEvent::Toggle => {
                    if self.main.window.isKeyWindow() {
                        self.hide()
                    } else {
                        show(&self.main.window)
                    }
                }
                DesktopEvent::Settings => self.prefs(d),
                DesktopEvent::Quit => return true,
                DesktopEvent::Selection(text) => {
                    self.core.capture(text);
                    self.main.set_source(&self.core.source);
                    self.main.refresh(&self.core, self.prefs.is_none());
                    show(&self.main.window);
                    self.main.focus();
                }
                DesktopEvent::Error(e) => {
                    self.core.set_status(e, true);
                    self.main.status(&self.core);
                    show(&self.main.window);
                }
            }
        }
        for evt in self.core.poll() {
            match evt {
                Event::Changed => self.main.refresh(&self.core, self.prefs.is_none()),
                Event::Models(id, models) => {
                    if let Some(p) = self.prefs.as_mut() {
                        p.loaded(id, models);
                    }
                }
            }
        }
        false
    }
}

#[derive(Default)]
struct State {
    smoke: RefCell<Option<smoke::Smoke>>,
    client: RefCell<Option<Translator>>,
    timer: RefCell<Option<R<NSTimer>>>,
    event_monitor: RefCell<Option<R<AnyObject>>>,
}
define_class!(
    // SAFETY: NSObject has no subclass constraints. All AppKit state is
    // main-thread confined. Modal panels can reenter, so callbacks try_borrow.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = State]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}
    unsafe impl NSApplicationDelegate for Delegate {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn launch(&self,_:&NSNotification){
            let m=self.mtm();
            let app=NSApplication::sharedApplication(m);
            app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
            menu::install(self);
            let client=match Translator::new(self) {
                Ok(Some(t))=>t,
                Ok(None)=>{app.terminate(None);return}
                Err(e)=>{warn(m,"Не удалось запустить Translator",&e);app.terminate(None);return}
            };
            self.ivars().client.replace(Some(client));
            // SAFETY: poll: takes one NSTimer. Invalidate it before releasing state.
            let timer=unsafe { NSTimer::scheduledTimerWithTimeInterval_target_selector_userInfo_repeats(
                0.04,self,sel!(poll:),None,true) };
            self.ivars().timer.replace(Some(timer));
            self.install_monitor();
            if std::env::args().any(|x|x=="--ui-smoke") {self.ivars().smoke.replace(Some(smoke::Smoke::new()));}
        }
        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn reopen(&self,_:&NSApplication,_:bool)->bool{
            self.with_client(|c|show(&c.main.window));
            true
        }
        #[unsafe(method(applicationShouldTerminate:))]
        fn can_quit(&self,_:&NSApplication)->NSApplicationTerminateReply{
            let Ok(mut borrow)=self.ivars().client.try_borrow_mut() else{return NSApplicationTerminateReply::TerminateCancel};
            if let Some(t)=borrow.as_mut(){
                if !t.drop_prefs(false){return NSApplicationTerminateReply::TerminateCancel;}
                t.save_window();
            }
            NSApplicationTerminateReply::TerminateNow
        }
        #[unsafe(method(applicationWillTerminate:))]
        fn terminate(&self,_:&NSNotification){
            if let Some(timer)=self.ivars().timer.take(){timer.invalidate();}
            if let Some(monitor)=self.ivars().event_monitor.take(){
                // SAFETY: token was created by addLocalMonitor below and used once.
                unsafe {NSEvent::removeMonitor(&monitor)};
            }
            self.ivars().client.take();
        }
    }
    unsafe impl NSWindowDelegate for Delegate {
        #[unsafe(method(windowShouldClose:))]
        fn close(&self,w:&NSWindow)->bool{
            let mut quit=false;
            self.with_client(|t|{
                if std::ptr::eq(w,&*t.main.window) {
                    if t.core.config.settings.behavior.minimize_to_tray_on_close &&
                        t.desktop.as_ref().is_some_and(Desktop::tray_available) { t.hide(); } else {quit=true;}
                }else{t.drop_prefs(false);}
            });
            if quit {NSApplication::sharedApplication(self.mtm()).terminate(None);}
            false
        }
        #[unsafe(method(windowDidResize:))]
        fn resize(&self,_:&NSNotification){self.schedule_save();}
        #[unsafe(method(windowDidMove:))]
        fn moved(&self,_:&NSNotification){self.schedule_save();}
    }
    unsafe impl NSTextDelegate for Delegate {
        #[unsafe(method(textDidChange:))]
        fn changed(&self,_:&NSNotification){
            self.with_client(|s|s.main.source_changed());
        }
    }
    unsafe impl NSTextViewDelegate for Delegate {}
    unsafe impl NSSplitViewDelegate for Delegate {
        #[unsafe(method(splitView:constrainMinCoordinate:ofSubviewAt:))]
        fn min_coord(&self,_:&NSSplitView,min:f64,_:isize)->f64{min.max(272.)}
        #[unsafe(method(splitView:constrainMaxCoordinate:ofSubviewAt:))]
        fn max_coord(&self,s:&NSSplitView,max:f64,_:isize)->f64{max.min(s.bounds().size.width-272.)}
    }
    impl Delegate {
        #[unsafe(method(onCommand:))]
        fn on_command(&self,sender:&AnyObject) {
            let tag=sender.downcast_ref::<NSControl>().map(|c|c.tag())
                .or_else(||sender.downcast_ref::<NSMenuItem>().map(|i|i.tag())).unwrap_or_default();
            self.with_client(|s|s.action(self,Action::from_tag(tag)));
        }
        #[unsafe(method(poll:))]
        fn on_timer(&self,timer:&NSTimer){
            let mut quit=false;
            self.with_client(|c|{
                quit=c.poll(self);
                if !c.core.is_busy(){
                    timer.setFireDate(&NSDate::dateWithTimeIntervalSinceNow(0.18));
                }
            });
            if let Some(mut run)=self.ivars().smoke.take(){
                match run.advance(self){
                    Ok(true)=>quit=true,
                    Ok(false)=>{self.ivars().smoke.replace(Some(run));},
                    Err(e)=>{eprintln!("UI_SMOKE_FAILED: {e}");std::process::exit(1)}
                }
            }
            if quit {NSApplication::sharedApplication(self.mtm()).terminate(None);}
        }
    }
);

impl Delegate {
    fn with_client(&self, f: impl FnOnce(&mut Translator)) {
        if let Ok(mut b) = self.ivars().client.try_borrow_mut() {
            if let Some(c) = b.as_mut() {
                f(c);
            }
        }
    }
    fn schedule_save(&self) {
        self.with_client(|s| s.save_after = Some(Instant::now() + Duration::from_millis(550)));
    }
    fn install_monitor(&self) {
        // Only local app events, never another application's keystrokes. Handle
        // Escape and command-wheel before NSTextView consumes the event.
        let delegate = self.retain();
        let block = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
            // SAFETY: AppKit retains each event for this synchronous callback.
            let e = unsafe { event.as_ref() };
            let mut handled = false;
            delegate.with_client(|c| {
                let Some(w) = e.window(delegate.mtm()) else {
                    return;
                };
                let main = std::ptr::eq(&*w, &*c.main.window);
                let pref = c
                    .prefs
                    .as_ref()
                    .is_some_and(|p| std::ptr::eq(&*w, &*p.window));
                if !w.isKeyWindow() || !(main || pref) {
                    return;
                }
                let keys = e.modifierFlags();
                let cmd_or_ctrl =
                    keys.intersects(NSEventModifierFlags::Command | NSEventModifierFlags::Control);
                if e.r#type() == NSEventType::ScrollWheel && main && cmd_or_ctrl {
                    let dy = e.scrollingDeltaY();
                    if dy != 0. && c.last_zoom.elapsed() >= Duration::from_millis(80) {
                        c.last_zoom = Instant::now();
                        c.action(
                            &delegate,
                            if dy > 0. {
                                Action::Larger
                            } else {
                                Action::Smaller
                            },
                        );
                    }
                    handled = true;
                } else if main
                    && e.r#type() == NSEventType::KeyDown
                    && cmd_or_ctrl
                    && matches!(e.keyCode(), 36 | 76)
                    && !c.main.has_marked_text()
                {
                    if !e.isARepeat() {
                        c.action(&delegate, Action::Translate);
                    }
                    handled = true;
                } else if e.r#type() == NSEventType::KeyDown && e.keyCode() == 53 && !cmd_or_ctrl {
                    if main && c.main.has_marked_text() {
                        return;
                    }
                    c.action(&delegate, Action::Escape);
                    handled = true;
                }
            });
            if handled {
                std::ptr::null_mut()
            } else {
                event.as_ptr()
            }
        });
        // SAFETY: typed event block returns only the original event or nil;
        // AppKit invokes local monitors on its main thread.
        let token = unsafe {
            NSEvent::addLocalMonitorForEventsMatchingMask_handler(
                NSEventMask::ScrollWheel | NSEventMask::KeyDown,
                &block,
            )
        };
        self.ivars().event_monitor.replace(token);
    }
}

fn main() {
    if std::env::args().any(|x| x == "--version" || x == "-V") {
        println!("Translator Rust {VERSION} (AppKit)");
        return;
    }
    let m = M::new().expect("AppKit main thread");
    autoreleasepool(|_| {
        let app = NSApplication::sharedApplication(m);
        let this = Delegate::alloc(m).set_ivars(State::default());
        // SAFETY: superclass is NSObject, whose init takes no parameters.
        let delegate: R<Delegate> = unsafe { msg_send![super(this), init] };
        app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        app.run();
        app.setDelegate(None);
    });
}
