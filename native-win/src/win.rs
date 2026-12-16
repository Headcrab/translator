//! Standard Win32 frontend. No embedded browser, canvas or GPU surface.
use crate::catalog::{as_plain, as_windows, connection, Form, List, ModelForm, PROVIDERS};
use std::{
    collections::BTreeMap,
    ffi::OsString,
    mem::size_of,
    os::windows::ffi::OsStringExt,
    path::PathBuf,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use translator_native::{
    config::{self, Hotkey, Model, Prompt, Provider, Settings},
    desktop::{self, Desktop, DesktopEvent},
    icon_rgba, llm, Controller, Event, Instance, NAME, REPOSITORY, VERSION,
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::{
            Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED},
            Console::{AttachConsole, ATTACH_PARENT_PROCESS},
            LibraryLoader::GetModuleHandleW,
            Registry::*,
        },
        UI::{
            Controls::{Dialogs::*, *},
            HiDpi::*,
            Input::KeyboardAndMouse::*,
            Shell::ShellExecuteW,
            WindowsAndMessaging::*,
        },
    },
};
mod dialogs;
mod widgets;
use dialogs::*;
use widgets::*;
mod settings;
use settings::{Panel, PanelResult};

use crate::layout::*;
const EXIT: usize = 200;
const ABOUT: usize = 201;
const SELECT_ALL: usize = 202;
const PASTE: usize = 203;
const COPY_SEL: usize = 204;
const CUT: usize = 205;
const UNDO: usize = 206;
const ZOOM_IN: usize = 207;
const ZOOM_OUT: usize = 208;
const HIDE: usize = 209;
const SHORTCUTS: usize = 210;
const EDIT_MODEL: usize = 211;
const CANCEL: usize = 212;
const MENU_GO: usize = 213;
const TIMER: usize = 44;

fn menu() -> HMENU {
    unsafe {
        let menu = CreateMenu();
        for (title, items) in [
            (
                "&Файл",
                &[
                    (PREFS, "&Настройки…\tCtrl+,"),
                    (EDIT_MODEL, "Изменить &модель…"),
                    (0, ""),
                    (HIDE, "&Скрыть\tEsc"),
                    (EXIT, "В&ыход\tCtrl+Q"),
                ][..],
            ),
            (
                "&Правка",
                &[
                    (UNDO, "Отменить ввод\tCtrl+Z"),
                    (0, ""),
                    (CUT, "Вырезать\tCtrl+X"),
                    (COPY_SEL, "Копировать\tCtrl+C"),
                    (PASTE, "Вставить\tCtrl+V"),
                    (SELECT_ALL, "Выделить всё\tCtrl+A"),
                    (0, ""),
                    (ZOOM_IN, "Увеличить текст\tCtrl++"),
                    (ZOOM_OUT, "Уменьшить текст\tCtrl+-"),
                ],
            ),
            (
                "&Перевод",
                &[
                    (MENU_GO, "Перевести\tCtrl+Enter"),
                    (CANCEL, "Остановить\tEsc"),
                    (0, ""),
                    (COPY, "Копировать перевод"),
                    (COPY_HIDE, "Копировать и скрыть\tCtrl+Shift+Y"),
                    (RESET, "Очистить"),
                ],
            ),
            (
                "&Справка",
                &[
                    (SHORTCUTS, "Клавиши и управление\tF1"),
                    (ABOUT, "О программе…"),
                ],
            ),
        ] {
            let popup = CreatePopupMenu();
            for &(id, label) in items {
                AppendMenuW(
                    popup,
                    if id == 0 { MF_SEPARATOR } else { MF_STRING },
                    id,
                    wide(label).as_ptr(),
                );
            }
            AppendMenuW(menu, MF_POPUP, popup as usize, wide(title).as_ptr());
        }
        menu
    }
}

fn make_main(c: &Controller) -> Result<Window, String> {
    let name = if c.demo {
        "Translator Rust • Демо без сети"
    } else {
        NAME
    };
    let mut w = Window::new(null_mut(), name, &c.config.settings.window, menu())?;
    w.label(LANG_TITLE, "Язык перевода");
    w.dropdown(LANG);
    w.label(MODEL_TITLE, "Модель");
    w.dropdown(MODEL);
    w.label(PROMPT_TITLE, "Промпт");
    w.dropdown(PROMPT);
    w.button(PREFS, "Настройки…");
    w.label(SOURCE_TITLE, "Исходный текст");
    w.edit(SOURCE, (ES_MULTILINE | ES_WANTRETURN) as u32);
    w.label(RESULT_TITLE, "Перевод");
    w.edit(RESULT, (ES_MULTILINE | ES_READONLY | ES_NOHIDESEL) as u32);
    w.add(
        GO,
        "BUTTON",
        "Перевести",
        WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
        0,
    );
    w.button(COPY, "Копировать");
    w.button(COPY_HIDE, "Копировать и скрыть");
    w.button(RESET, "Очистить");
    w.add(PROGRESS, "msctls_progress32", "", PBS_MARQUEE, 0);
    w.label(STATUS, "");
    w.complete()?;
    w.put(SOURCE, &c.source);
    Ok(w)
}

fn load_main(w: &mut Window, c: &Controller) {
    let s = &c.config.settings;
    w.theme(s, &[SOURCE_TITLE, RESULT_TITLE], &[SOURCE, RESULT]);
    for (id, list, title) in [
        (LANG, List::Languages, "Добавьте язык"),
        (MODEL, List::Models, "Добавьте модель"),
        (PROMPT, List::Prompts, "По умолчанию"),
    ] {
        combo(w.at(id), &list.rows(s, ""), list.selected(s));
        send(w.at(id), CB_SETCUEBANNER, 0, wide(title).as_ptr() as isize);
        send(w.at(id), CB_SETDROPPEDWIDTH, (w.d * 325 / 96) as usize, 0);
    }
    layout_main(w);
}
fn process_shortcuts(m: &MSG, settings: bool) -> Option<usize> {
    let ctrl = held(VK_CONTROL);
    let shift = held(VK_SHIFT);
    let alt = held(VK_MENU);
    if m.message == WM_MOUSEWHEEL && ctrl && !settings {
        let step = (m.wParam >> 16) as i16;
        if step != 0 {
            return Some(if step > 0 { ZOOM_IN } else { ZOOM_OUT });
        }
    }
    if !matches!(m.message, WM_KEYDOWN | WM_SYSKEYDOWN) {
        return None;
    }
    let key = m.wParam as u16;
    if ctrl && !alt && key == VK_A && is_edit(m.hwnd) {
        send(m.hwnd, EM_SETSEL, 0, -1);
        return Some(0);
    }
    // Preserve Esc/Enter while a combo is expanded.
    if matches!(key, VK_ESCAPE | VK_RETURN) && send(m.hwnd, CB_GETDROPPEDSTATE, 0, 0) == 1 {
        return None;
    }
    if settings {
        return match key {
            VK_ESCAPE => Some(CLOSE),
            VK_UP if alt => Some(UP),
            VK_DOWN if alt => Some(DOWN),
            VK_S | VK_RETURN if ctrl => Some(SAVE),
            _ => None,
        };
    }
    match key {
        VK_ESCAPE => Some(HIDE),
        VK_F1 => Some(SHORTCUTS),
        VK_RETURN if ctrl => Some(MENU_GO),
        VK_Y if ctrl && shift => Some(COPY_HIDE),
        VK_Q if ctrl => Some(EXIT),
        VK_OEM_COMMA if ctrl => Some(PREFS),
        VK_ADD | VK_OEM_PLUS if ctrl => Some(ZOOM_IN),
        VK_SUBTRACT | VK_OEM_MINUS if ctrl => Some(ZOOM_OUT),
        _ => None,
    }
}

struct App {
    c: Controller,
    desktop: Option<Desktop>,
    instance: Option<Instance>,
    panel: Option<Panel>,
    w: Window,
    debug: bool,
    exit: bool,
    pending_save: Option<Instant>,
    last_display: String,
    was_busy: bool,
}

impl App {
    fn new(mut c: Controller, instance: Option<Instance>, debug: bool) -> Result<Self, String> {
        let mut w = make_main(&c)?;
        let addr = w.h as usize;
        let wake = move || unsafe {
            PostMessageW(addr as HWND, WAKE, 0, 0);
        };
        c.set_waker(wake);
        let desktop = if c.demo {
            None
        } else {
            let (pixels, width, height) = icon_rgba();
            let mut bridge = Desktop::new(wake, pixels, width, height);
            let key = &c.config.settings.hotkey;
            if let Err(e) = bridge.set_hotkey(&key.modifiers, &key.key) {
                c.set_status(format!("Горячая клавиша недоступна: {e}"), true);
            }
            Some(bridge)
        };
        load_main(&mut w, &c);
        let mut app = Self {
            c,
            desktop,
            instance,
            panel: None,
            w,
            debug,
            exit: false,
            pending_save: None,
            last_display: String::new(),
            was_busy: false,
        };
        app.refresh();
        let start_hidden = !app.c.demo && app.c.config.settings.behavior.start_minimized;
        if start_hidden {
            app.hide()
        } else {
            app.raise();
            focus(app.w.at(SOURCE));
        }
        unsafe {
            SetTimer(app.w.h, TIMER, 450, None);
        }
        Ok(app)
    }
    fn tray(&self) -> bool {
        self.desktop.as_ref().is_some_and(Desktop::tray_available)
    }
    fn raise(&self) {
        if let Some(p) = &self.panel {
            raise(p.w.h)
        } else {
            raise(self.w.h)
        }
    }
    fn hide(&mut self) {
        if self.panel.is_some() {
            return;
        }
        self.remember();
        unsafe {
            ShowWindow(
                self.w.h,
                if self.tray() {
                    SW_HIDE
                } else {
                    SW_SHOWMINIMIZED
                },
            );
        }
    }
    fn remember(&mut self) {
        if self.c.demo {
            return;
        }
        if let Some(g) = self.w.geometry() {
            if self.c.config.settings.window != g {
                self.c.config.settings.window = g;
                self.pending_save = Some(Instant::now() + Duration::from_millis(450));
            }
        }
    }
    fn save(&mut self) {
        self.pending_save = None;
        if let Err(e) = self.c.save_selection() {
            self.c.set_status(e, true);
            self.refresh()
        }
    }
    fn refresh(&mut self) {
        let w = &self.w;
        let busy = self.c.is_busy();
        let available = !self.c.translation.is_empty();
        if self.last_display != self.c.translation {
            // Preserve the user's selection during updates and avoid resetting
            // the source IME or undo stack while a translation streams.
            let result = w.at(RESULT);
            let (mut start, mut end) = (0u32, 0u32);
            send(
                result,
                EM_GETSEL,
                (&mut start as *mut u32) as usize,
                (&mut end as *mut u32) as isize,
            );
            let first = send(result, EM_GETFIRSTVISIBLELINE, 0, 0);
            w.put(RESULT, &self.c.translation);
            if available && start < end {
                send(result, EM_SETSEL, start as usize, end as isize);
                send(result, EM_LINESCROLL, 0, first);
            } else if busy {
                let n = unsafe { GetWindowTextLengthW(result) };
                send(result, EM_SETSEL, n as usize, n as isize);
                send(result, EM_SCROLLCARET, 0, 0);
            }
            self.last_display.clone_from(&self.c.translation);
        }
        w.put(STATUS, &self.c.status);
        w.put(
            GO,
            if busy {
                "Остановить"
            } else if w.dims().0 < 680 {
                "Перевести"
            } else {
                "Перевести   Ctrl+Enter"
            },
        );
        w.visible(PROGRESS, busy);
        if self.was_busy != busy {
            if self.debug {
                eprintln!("translator: busy={busy}; error={}", self.c.is_error)
            }
            send(w.at(PROGRESS), PBM_SETMARQUEE, busy as usize, 28);
            self.was_busy = busy;
        }
        for id in [LANG, MODEL, PROMPT, PREFS, RESET] {
            w.enabled(id, !busy);
        }
        send(w.at(SOURCE), EM_SETREADONLY, busy as usize, 0);
        for id in [COPY, COPY_HIDE] {
            w.enabled(id, available);
        }
        unsafe {
            let menu = GetMenu(w.h);
            for (id, ok) in [
                (PREFS, !busy),
                (EDIT_MODEL, !busy),
                (MENU_GO, !busy),
                (CANCEL, busy),
                (RESET, !busy),
                (COPY, available),
                (COPY_HIDE, available),
            ] {
                EnableMenuItem(
                    menu,
                    id as u32,
                    MF_BYCOMMAND | if ok { MF_ENABLED } else { MF_GRAYED },
                );
            }
        }
        self.count();
    }
    fn count(&self) {
        let n = self.w.txt(SOURCE).chars().count();
        let m = self.c.translation.chars().count();
        self.w.put(SOURCE_TITLE, &format!("Исходный текст  ·  {n}"));
        self.w.put(RESULT_TITLE, &format!("Перевод  ·  {m}"));
    }
    fn selection(&mut self) {
        let s = &mut self.c.config.settings;
        for (id, list) in [
            (MODEL, List::Models),
            (LANG, List::Languages),
            (PROMPT, List::Prompts),
        ] {
            if let Some(i) = self.w.select(id) {
                if list.selected(s) != Some(i) {
                    list.select(s, i);
                    self.pending_save = Some(Instant::now() + Duration::from_millis(350));
                }
            }
        }
    }
    fn translate(&mut self) {
        if self.c.is_busy() {
            return;
        }
        self.selection();
        self.c.source = self.w.txt(SOURCE);
        if !self.c.demo && !self.c.source.trim().is_empty() {
            if let Some(model) = self.c.current_model() {
                if !consent(self.w.h, &mut self.c, &model, false, false) {
                    self.c.set_status("Отправка отменена.", false);
                    self.refresh();
                    return;
                }
            }
        }
        if let Err(e) = self.c.start() {
            self.c.set_status(e, true);
        }
        self.refresh();
    }
    fn copy(&mut self, hide: bool) {
        if self.c.translation.is_empty() {
            return;
        }
        let h = self.w.at(RESULT);
        let (mut a, mut b) = (0u32, 0u32);
        send(
            h,
            EM_GETSEL,
            (&mut a as *mut u32) as usize,
            (&mut b as *mut u32) as isize,
        );
        let line = send(h, EM_GETFIRSTVISIBLELINE, 0, 0);
        let seq = unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() };
        send(h, EM_SETSEL, 0, -1);
        send(h, WM_COPY, 0, 0);
        send(h, EM_SETSEL, a as usize, b as isize);
        send(
            h,
            EM_LINESCROLL,
            0,
            line - send(h, EM_GETFIRSTVISIBLELINE, 0, 0),
        );
        let copied =
            unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() }
                != seq;
        if copied {
            self.c.set_status("Перевод скопирован.", false);
            if hide {
                self.hide();
            }
        } else {
            self.c
                .set_status("Буфер обмена занят. Повторите копирование.", true);
        }
        self.refresh();
    }
    fn zoom(&mut self, id: usize) {
        let s = &mut self.c.config.settings;
        let step = if id == ZOOM_IN { 1 } else { -1 };
        s.font.size = (s.font.size + step).clamp(8, 72);
        self.w
            .theme(s, &[SOURCE_TITLE, RESULT_TITLE], &[SOURCE, RESULT]);
        self.pending_save = Some(Instant::now() + Duration::from_millis(400));
    }
    fn open_settings(&mut self, edit: bool) {
        if self.panel.is_some() {
            self.raise();
            return;
        }
        if self.c.is_busy() {
            self.c
                .set_status("Сначала остановите или завершите перевод.", false);
            self.refresh();
            return;
        }
        self.selection();
        self.remember();
        self.raise();
        match Panel::new(self.w.h, &self.c, edit) {
            Ok(p) => {
                enable(self.w.h, false);
                raise(p.w.h);
                focus(p.first_focus(edit));
                self.panel = Some(p);
            }
            Err(e) => error(self.w.h, &e),
        }
    }
    fn panel_action(&mut self, id: usize, n: u32) {
        if let Some(p) = &mut self.panel {
            match p.command(id, n, &mut self.c, &mut self.desktop) {
                Ok(PanelResult::Stay) => {}
                Ok(action) => {
                    self.c.cancel_catalog();
                    enable(self.w.h, true);
                    self.panel.take();
                    if action == PanelResult::Saved {
                        self.pending_save = None;
                        load_main(&mut self.w, &self.c);
                        self.refresh();
                    }
                    self.raise();
                    focus(self.w.at(SOURCE));
                }
                Err(e) => error(p.w.h, &e),
            }
        }
    }
    fn main_action(&mut self, id: usize, n: u32) {
        if self.panel.is_some() {
            return;
        }
        match id {
            MODEL | LANG | PROMPT if n == CBN_SELCHANGE => self.selection(),
            SOURCE if n == EN_CHANGE => self.count(),
            GO if self.c.is_busy() => {
                self.c.cancel();
                self.refresh();
            }
            GO | MENU_GO => self.translate(),
            CANCEL | HIDE if self.c.is_busy() => {
                self.c.cancel();
                self.refresh();
            }
            HIDE => self.hide(),
            COPY | COPY_HIDE => self.copy(id == COPY_HIDE),
            RESET if !self.c.is_busy() => {
                self.c.source.clear();
                self.c.translation.clear();
                self.w.put(SOURCE, "");
                self.c.set_status("Готов к переводу", false);
                self.refresh();
                focus(self.w.at(SOURCE));
            }
            ABOUT => about(self.w.h),
            SHORTCUTS => {
                let hot = &self.c.config.settings.hotkey;
                let label = if self.c.demo || hot.key.is_empty() {
                    "отключено".into()
                } else {
                    hot.modifiers
                        .iter()
                        .chain([&hot.key])
                        .cloned()
                        .collect::<Vec<_>>()
                        .join("+")
                };
                message(self.w.h,&format!("Захват выделенного текста: {label}\nЗахват не отправляет текст в сеть.\n\nCtrl+Enter   Перевести\nEsc   Остановить или скрыть\nCtrl+Shift+Y   Копировать перевод и скрыть\nCtrl+колесо   Масштаб текста\nCtrl+,   Настройки\nAlt+↑/↓   Переместить запись в настройках"),MB_OK|MB_ICONINFORMATION);
            }
            UNDO | SELECT_ALL | CUT | COPY_SEL | PASTE => {
                let mut h = unsafe { GetFocus() };
                if !is_edit(h) {
                    h = self.w.at(SOURCE);
                    focus(h);
                }
                let msg = match id {
                    UNDO => WM_UNDO,
                    CUT => WM_CUT,
                    COPY_SEL => WM_COPY,
                    PASTE => WM_PASTE,
                    _ => EM_SETSEL,
                };
                send(h, msg, 0, if id == SELECT_ALL { -1 } else { 0 });
            }
            ZOOM_IN | ZOOM_OUT => self.zoom(id),
            PREFS | EDIT_MODEL => self.open_settings(id == EDIT_MODEL),
            CLOSE if self.tray() && self.c.config.settings.behavior.minimize_to_tray_on_close => {
                self.hide()
            }
            EXIT | CLOSE => self.exit = true,
            _ => {}
        }
    }
    fn poll(&mut self, timer: bool) {
        if timer {
            self.remember();
            if self.pending_save.is_some_and(|t| t <= Instant::now()) {
                self.save();
            }
            if self.instance.as_mut().is_some_and(Instance::take_raise) {
                self.raise();
            }
        }
        let events = self.desktop.as_mut().map(Desktop::poll).unwrap_or_default();
        for e in events {
            match e {
                DesktopEvent::Open => self.raise(),
                DesktopEvent::Toggle if self.panel.is_some() => self.raise(),
                DesktopEvent::Toggle => {
                    if unsafe { IsWindowVisible(self.w.h) != 0 && IsIconic(self.w.h) == 0 } {
                        self.hide()
                    } else {
                        self.raise()
                    }
                }
                DesktopEvent::Settings => self.open_settings(false),
                DesktopEvent::Quit => {
                    self.panel_action(CLOSE, 0);
                    self.exit = self.panel.is_none();
                }
                DesktopEvent::Selection(t) => {
                    self.c.capture(t);
                    self.w.put(SOURCE, &self.c.source);
                    self.refresh();
                    self.raise();
                    if self.panel.is_none() {
                        focus(self.w.at(SOURCE));
                    }
                }
                DesktopEvent::Error(e) => {
                    self.c.set_status(e, true);
                    self.refresh();
                    self.raise();
                }
            }
        }
        for e in self.c.poll() {
            match e {
                Event::Changed => self.refresh(),
                Event::Models(id, models) => {
                    if let Some(p) = &mut self.panel {
                        p.on_models(id, models)
                    }
                }
            }
        }
    }
    fn pump(&mut self) {
        let mut m = MSG::default();
        while !self.exit && unsafe { GetMessageW(&mut m, null_mut(), 0, 0) } > 0 {
            if m.hwnd == self.w.h {
                match m.message {
                    WAKE => {
                        self.poll(false);
                        continue;
                    }
                    WM_TIMER if m.wParam == TIMER => {
                        self.poll(true);
                        continue;
                    }
                    COMMAND => {
                        self.main_action(m.wParam, m.lParam as u32);
                        continue;
                    }
                    LAYOUT => {
                        layout_main(&self.w);
                        self.w.put(
                            GO,
                            if self.c.is_busy() {
                                "Остановить"
                            } else if self.w.dims().0 < 680 {
                                "Перевести"
                            } else {
                                "Перевести   Ctrl+Enter"
                            },
                        );
                        continue;
                    }
                    RETHEME => {
                        self.w.theme(
                            &self.c.config.settings,
                            &[SOURCE_TITLE, RESULT_TITLE],
                            &[SOURCE, RESULT],
                        );
                        layout_main(&self.w);
                        continue;
                    }
                    _ => {}
                }
            }
            if let Some(p) = &mut self.panel {
                if m.hwnd == p.w.h {
                    match m.message {
                        COMMAND => {
                            self.panel_action(m.wParam, m.lParam as u32);
                            continue;
                        }
                        LAYOUT => {
                            p.layout();
                            continue;
                        }
                        RETHEME => {
                            p.retheme();
                            continue;
                        }
                        _ => {}
                    }
                }
            }
            let current = self.panel.as_ref().map_or(self.w.h, |p| p.w.h);
            if m.hwnd == current || unsafe { IsChild(current, m.hwnd) != 0 } {
                if let Some(id) = process_shortcuts(&m, self.panel.is_some()) {
                    if id != 0 {
                        if self.panel.is_some() {
                            self.panel_action(id, 0)
                        } else {
                            self.main_action(id, 0)
                        }
                    }
                    continue;
                }
                if unsafe { IsDialogMessageW(current, &m) } != 0 {
                    continue;
                }
            }
            unsafe {
                TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
        self.remember();
        if self.pending_save.is_some() {
            self.save()
        }
        unsafe {
            KillTimer(self.w.h, TIMER);
        }
    }
}

fn start(demo: bool, debug: bool) -> Result<(), String> {
    let c = Controller::load(demo)?;
    let instance = if demo {
        None
    } else {
        match Instance::acquire(&c.config.settings_path)
            .map_err(|e| format!("Не удалось открыть профиль: {e}"))?
        {
            Some(i) => Some(i),
            None => return Ok(()),
        }
    };
    register()?;
    let mut app = App::new(c, instance, debug)?;
    app.pump();
    Ok(())
}
pub fn run() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let has = |s: &str| args.iter().any(|a| a == s);
    let debug = has("--debug");
    if has("--help") || has("--version") || debug {
        unsafe {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
    if has("--version") {
        println!("{NAME} {VERSION}");
        return;
    }
    if has("--help") {
        println!("{NAME} {VERSION}\n--demo    Автономный пример без ключей и сети\n--debug   Журнал состояния без текста и ключей\n--version Версия приложения");
        return;
    }
    let initialized = unsafe { CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) } >= 0;
    if let Err(e) = start(has("--demo"), debug) {
        error(null_mut(), &e)
    }
    if initialized {
        unsafe {
            CoUninitialize();
        }
    }
}
