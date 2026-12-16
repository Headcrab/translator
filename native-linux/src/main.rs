//! The Linux frontend is made of standard GTK widgets. Network I/O, profile
//! migration, credential handling and desktop integration live in the shared core.
mod chooser;
mod model;
mod settings;
mod widgets;

use gtk::{
    gdk, gdk_pixbuf,
    glib::{self, Propagation},
    pango,
    prelude::*,
    Orientation,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};
use translator_native::{
    config::{self, Hotkey},
    desktop::{Desktop, DesktopEvent},
    icon_rgba, llm, Controller, Event, Instance, EXAMPLE, NAME, REPOSITORY, VERSION,
};
use widgets::*;

type CatalogResult = (u64, Result<Vec<llm::ModelInfo>, String>);

struct Ui {
    main: gtk::Window,
    source: gtk::TextView,
    result: gtk::TextView,
    language: gtk::ComboBoxText,
    prompt: gtk::ComboBoxText,
    model: gtk::ComboBoxText,
    primary: gtk::Button,
    copy: gtk::Button,
    copy_hide: gtk::Button,
    clear: gtk::Button,
    key: gtk::Button,
    status: gtk::Label,
    shortcut: gtk::Label,
    spinner: gtk::Spinner,
    css: gtk::CssProvider,
    system_dark: bool,
    controller: RefCell<Controller>,
    desktop: RefCell<Option<Desktop>>,
    instance: RefCell<Option<Instance>>,
    catalog: Rc<RefCell<Option<CatalogResult>>>,
    populating: Cell<bool>,
    modal: Cell<bool>,
    rendered: Cell<usize>,
    save_at: Cell<Option<Instant>>,
    debug: bool,
}

#[derive(Clone, Copy)]
enum Action {
    Translate,
    Cancel,
    Copy,
    CopyHide,
    Clear,
    Paste,
    Settings,
    Key,
    Example,
    About,
    Quit,
}

fn clipboard() -> gtk::Clipboard {
    gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD)
}

fn section(label_text: &str, view: &gtk::TextView, buttons: &[&gtk::Button]) -> gtk::Box {
    let area = column(6);
    let header = row(6);
    header.pack_start(&title(label_text), true, true, 0);
    for button in buttons {
        header.pack_start(*button, false, false, 0);
    }
    area.pack_start(&header, false, false, 0);
    area.pack_start(&scroll(view, 82), true, true, 0);
    let count = label("");
    count.style_context().add_class("dim-label");
    count.set_xalign(1.0);
    let buf = buffer(view);
    count.set_text(&format!("Знаков: {}", buf.char_count()));
    buf.connect_changed(glib::clone!(@weak count => move |buf| {
        count.set_text(&format!("Знаков: {}", buf.char_count()));
    }));
    area.pack_start(&count, false, false, 0);
    area
}

impl Ui {
    fn build(controller: Controller, instance: Option<Instance>, debug: bool) -> Rc<Self> {
        let demo = controller.demo;
        let main = gtk::Window::new(gtk::WindowType::Toplevel);
        main.set_title(if demo {
            "Translator Rust · Демо"
        } else {
            NAME
        });
        main.set_size_request(555, 450);
        restore_size(&main, &controller.config.settings.window, (580, 470));
        let (rgba, width, height) = icon_rgba();
        let logo = gdk_pixbuf::Pixbuf::from_mut_slice(
            rgba.clone(),
            gdk_pixbuf::Colorspace::Rgb,
            true,
            8,
            width as i32,
            height as i32,
            (4 * width) as i32,
        );
        main.set_icon(Some(&logo));
        gtk::Window::set_default_icon(&logo);
        let desktop = (!demo).then(|| Desktop::new(|| {}, rgba, width, height));
        let outer = column(0);
        main.add(&outer);
        let menu_bar = gtk::MenuBar::new();
        outer.pack_start(&menu_bar, false, false, 0);
        let root = column(14);
        root.set_margin(16);
        outer.pack_start(&root, true, true, 0);

        let controls = row(12);
        let language = combo(15);
        let prompt = combo(23);
        let model = combo(32);
        for (name, control, grow) in [
            ("_Язык перевода", &language, false),
            ("_Промпт", &prompt, true),
            ("_Модель", &model, true),
        ] {
            let group = column(6);
            let caption = gtk::Label::with_mnemonic(name);
            caption.set_mnemonic_widget(Some(control));
            caption.set_xalign(0.);
            caption.style_context().add_class("dim-label");
            group.pack_start(&caption, false, false, 0);
            group.pack_start(control, false, false, 0);
            controls.pack_start(&group, grow, true, 0);
        }
        let preferences = icon_button("preferences-system-symbolic", "Настройки (Ctrl+,)");
        preferences.set_valign(gtk::Align::End);
        controls.pack_end(&preferences, false, false, 0);
        root.pack_start(&controls, false, false, 0);
        let source = editor(true);
        let result = editor(false);
        let css = gtk::CssProvider::new();
        for (view, name) in [(&source, "Исходный текст"), (&result, "Перевод")]
        {
            view.style_context()
                .add_provider(&css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
            if let Some(obj) = view.accessible() {
                obj.set_name(name);
            }
        }
        let paste = icon_button("edit-paste-symbolic", "Вставить текст из буфера (Ctrl+V)");
        let clear = icon_button("edit-clear-symbolic", "Очистить оба поля (Ctrl+L)");
        let copy = action(
            "Копировать",
            "edit-copy-symbolic",
            "Копировать перевод. Ctrl+Shift+Y также скроет окно.",
        );
        let copy_hide = icon_button(
            "window-minimize-symbolic",
            "Копировать перевод и скрыть окно (Ctrl+Shift+Y)",
        );
        let left = section("Исходный текст", &source, &[&paste, &clear]);
        let right = section("Перевод", &result, &[&copy, &copy_hide]);
        let split = gtk::Paned::new(Orientation::Horizontal);
        split.set_wide_handle(true);
        split.pack1(&left, true, false);
        split.pack2(&right, true, false);
        root.pack_start(&split, true, true, 0);
        let initialized = Cell::new(false);
        split.connect_size_allocate(move |pane, a| {
            let mode = if a.width() < 702 && a.height() >= 312 {
                Orientation::Vertical
            } else {
                Orientation::Horizontal
            };
            if !initialized.replace(true) || pane.orientation() != mode {
                let tall = mode == Orientation::Vertical;
                left.set_margin_end(if tall { 0 } else { 8 });
                right.set_margin_start(if tall { 0 } else { 8 });
                left.set_margin_bottom(if tall { 7 } else { 0 });
                right.set_margin_top(if tall { 7 } else { 0 });
                pane.set_orientation(mode);
                let px = if mode == Orientation::Horizontal {
                    a.width()
                } else {
                    a.height()
                };
                pane.set_position(px / 2);
            }
        });

        let footer = row(12);
        let spinner = gtk::Spinner::new();
        let status = label("");
        let shortcut = label("");
        for hint in [&status, &shortcut] {
            hint.set_ellipsize(pango::EllipsizeMode::End);
            hint.set_width_chars(12);
            hint.set_hexpand(true);
        }
        shortcut.style_context().add_class("dim-label");
        let stack = column(3);
        stack.pack_start(&status, false, false, 0);
        stack.pack_start(&shortcut, false, false, 0);
        footer.pack_start(&spinner, false, false, 0);
        footer.pack_start(&stack, true, true, 0);
        let key = gtk::Button::with_label("Добавить API-ключ");
        key.set_tooltip_text(Some("Открыть настройки выбранной модели"));
        let example = gtk::Button::with_label("Вернуть пример");
        let primary = gtk::Button::with_label("Перевести");
        primary.set_size_request(146, 42);
        primary.set_tooltip_text(Some("Перевести (Ctrl+Enter)"));
        primary.style_context().add_class("suggested-action");
        footer.pack_end(&primary, false, false, 0);
        footer.pack_end(&key, false, false, 0);
        if demo {
            footer.pack_end(&example, false, false, 0);
        }
        root.pack_end(&footer, false, false, 0);

        let ui = Rc::new(Self {
            main,
            source,
            result,
            language,
            prompt,
            model,
            primary,
            copy,
            copy_hide,
            clear,
            key,
            status,
            shortcut,
            spinner,
            css,
            system_dark: gtk::Settings::default()
                .is_some_and(|s| s.is_gtk_application_prefer_dark_theme()),
            controller: RefCell::new(controller),
            desktop: RefCell::new(desktop),
            instance: RefCell::new(instance),
            catalog: Rc::new(RefCell::new(None)),
            populating: Cell::new(false),
            modal: Cell::new(false),
            rendered: Cell::new(0),
            save_at: Cell::new(None),
            debug,
        });
        ui.menus(&menu_bar);
        for (button, action) in [
            (&ui.primary, Action::Translate),
            (&ui.copy, Action::Copy),
            (&ui.copy_hide, Action::CopyHide),
            (&ui.clear, Action::Clear),
            (&ui.key, Action::Key),
            (&preferences, Action::Settings),
            (&paste, Action::Paste),
            (&example, Action::Example),
        ] {
            let weak = Rc::downgrade(&ui);
            button.connect_clicked(move |_| {
                if let Some(ui) = weak.upgrade() {
                    ui.action(action);
                }
            });
        }
        for c in [&ui.language, &ui.prompt, &ui.model] {
            let weak = Rc::downgrade(&ui);
            c.connect_changed(move |_| {
                if let Some(ui) = weak.upgrade() {
                    ui.choose();
                }
            });
        }
        let weak = Rc::downgrade(&ui);
        buffer(&ui.source).connect_changed(move |buf| {
            if let Some(ui) = weak.upgrade() {
                ui.clear
                    .set_sensitive(buf.char_count() > 0 || ui.rendered.get() > 0);
            }
        });
        let weak = Rc::downgrade(&ui);
        ui.main.connect_delete_event(move |_, _| {
            if let Some(ui) = weak.upgrade() {
                if ui.tray()
                    && ui
                        .controller
                        .borrow()
                        .config
                        .settings
                        .behavior
                        .minimize_to_tray_on_close
                {
                    ui.hide();
                } else {
                    ui.action(Action::Quit);
                }
            }
            Propagation::Stop
        });
        let weak = Rc::downgrade(&ui);
        ui.main.connect_key_press_event(move |_, event| {
            let Some(ui) = weak.upgrade() else {
                return Propagation::Proceed;
            };
            use gdk::keys::constants as key;
            let k = event.keyval();
            let ctrl = event.state().contains(gdk::ModifierType::CONTROL_MASK);
            let shift = event.state().contains(gdk::ModifierType::SHIFT_MASK);
            let a = match k {
                key::Escape => Action::Cancel,
                key::Return | key::KP_Enter if ctrl => {
                    if ui.controller.borrow().is_busy() {
                        return Propagation::Stop;
                    }
                    Action::Translate
                }
                key::Y | key::y if ctrl && shift => Action::CopyHide,
                key::F1 => Action::About,
                key::comma if ctrl => Action::Settings,
                key::plus | key::equal | key::KP_Add if ctrl => {
                    ui.zoom(1);
                    return Propagation::Stop;
                }
                key::minus | key::KP_Subtract if ctrl => {
                    ui.zoom(-1);
                    return Propagation::Stop;
                }
                _ => return Propagation::Proceed,
            };
            ui.action(a);
            Propagation::Stop
        });
        for view in [&ui.source, &ui.result] {
            let weak = Rc::downgrade(&ui);
            view.connect_scroll_event(move |_, event| {
                if !event.state().contains(gdk::ModifierType::CONTROL_MASK) {
                    return Propagation::Proceed;
                }
                let step = match event.direction() {
                    gdk::ScrollDirection::Up => 1,
                    gdk::ScrollDirection::Down => -1,
                    gdk::ScrollDirection::Smooth => -event.delta().1.signum() as i32,
                    _ => 0,
                };
                if let Some(ui) = weak.upgrade() {
                    ui.zoom(step);
                }
                Propagation::Stop
            });
        }
        ui.set_source();
        ui.main.show_all();
        ui.refresh();
        ui.source.grab_focus();
        if !demo
            && ui
                .controller
                .borrow()
                .config
                .settings
                .behavior
                .start_minimized
        {
            ui.hide();
        }
        ui
    }

    fn menus(self: &Rc<Self>, bar: &gtk::MenuBar) {
        let accelerators = gtk::AccelGroup::new();
        self.main.add_accel_group(&accelerators);
        let submenu = |name| {
            let item = gtk::MenuItem::with_mnemonic(name);
            let menu = gtk::Menu::new();
            item.set_submenu(Some(&menu));
            bar.append(&item);
            menu
        };
        let add = |menu: &gtk::Menu, name, accel: &str, action| {
            let item = gtk::MenuItem::with_mnemonic(name);
            if !accel.is_empty() {
                let (key, mods) = gtk::accelerator_parse(accel);
                item.add_accelerator(
                    "activate",
                    &accelerators,
                    key,
                    mods,
                    gtk::AccelFlags::VISIBLE,
                );
            }
            let weak = Rc::downgrade(self);
            item.connect_activate(move |_| {
                if let Some(ui) = weak.upgrade() {
                    ui.action(action);
                }
            });
            menu.append(&item);
        };
        let file = submenu("_Файл");
        add(&file, "_Перевести", "<Primary>Return", Action::Translate);
        add(&file, "_Настройки…", "<Primary>comma", Action::Settings);
        file.append(&gtk::SeparatorMenuItem::new());
        add(&file, "В_ыход", "<Primary>q", Action::Quit);
        let edit = submenu("П_равка");
        add(&edit, "_Вставить в исходный текст", "", Action::Paste);
        add(
            &edit,
            "_Копировать перевод",
            "<Primary><Shift>c",
            Action::Copy,
        );
        add(
            &edit,
            "Копировать и с_крыть",
            "<Primary><Shift>y",
            Action::CopyHide,
        );
        edit.append(&gtk::SeparatorMenuItem::new());
        add(&edit, "_Очистить", "<Primary>l", Action::Clear);
        let help = submenu("_Справка");
        add(&help, "_О программе", "F1", Action::About);
    }

    fn about(&self) {
        let dlg = gtk::AboutDialog::new();
        dlg.set_transient_for(Some(&self.main));
        dlg.set_modal(true);
        dlg.set_program_name(NAME);
        dlg.set_version(Some(VERSION));
        dlg.set_logo(self.main.icon().as_ref());
        dlg.set_comments(Some("Перевод текста с помощью языковых моделей"));
        dlg.set_website(Some(REPOSITORY));
        dlg.set_website_label(Some(REPOSITORY));
        dlg.set_title("О программе");
        // GTK may create the close action lazily when the dialog is shown.
        dlg.show();
        for response in [
            gtk::ResponseType::Cancel,
            gtk::ResponseType::Close,
            gtk::ResponseType::DeleteEvent,
        ] {
            if let Some(btn) = dlg
                .widget_for_response(response)
                .and_then(|w| w.downcast::<gtk::Button>().ok())
            {
                btn.set_label("Закрыть");
            }
        }
        if self.debug {
            eprintln!(
                "[GTK AboutDialog] {} {}",
                dlg.version().unwrap_or_default(),
                dlg.website().unwrap_or_default()
            );
        }
        dlg.run();
        dlg.close();
    }

    fn set_source(&self) {
        let text = self.controller.borrow().source.clone();
        let buf = buffer(&self.source);
        buf.set_text(&text);
        buf.place_cursor(&buf.start_iter());
    }

    fn action(&self, action: Action) {
        if self.modal.get() {
            return;
        }
        if self.debug {
            eprintln!("[translator] Действие в окне");
        }
        match action {
            Action::Translate if self.controller.borrow().is_busy() => {
                self.controller.borrow_mut().cancel();
            }
            Action::Translate => {
                let text = content(&self.source);
                let connection = {
                    let c = self.controller.borrow();
                    if c.demo || text.trim().is_empty() {
                        None
                    } else {
                        c.current_model()
                    }
                };
                if let Some(model) = connection {
                    self.modal.set(true);
                    let accepted = self.authorize(&self.main, &model, false);
                    self.modal.set(false);
                    if !accepted {
                        return;
                    }
                }
                let mut c = self.controller.borrow_mut();
                c.source = text;
                if let Err(e) = c.start() {
                    c.set_status(e, true);
                }
            }
            Action::Cancel if self.controller.borrow().is_busy() => {
                self.controller.borrow_mut().cancel()
            }
            Action::Cancel => self.hide(),
            Action::Clear | Action::Example => {
                let sample = matches!(action, Action::Example);
                {
                    let mut c = self.controller.borrow_mut();
                    c.cancel();
                    c.source = if sample {
                        EXAMPLE.into()
                    } else {
                        String::new()
                    };
                    if sample {
                        c.config.settings.languages.current = "Русский".into();
                    }
                    c.translation.clear();
                    c.set_status(
                        if sample {
                            "Демо без сети: переведите готовый пример."
                        } else {
                            "Готов к переводу"
                        },
                        false,
                    );
                }
                self.set_source();
                if sample {
                    self.refresh();
                }
                self.source.grab_focus();
            }
            Action::Copy | Action::CopyHide => {
                {
                    let mut c = self.controller.borrow_mut();
                    if c.translation.is_empty() {
                        return;
                    }
                    clipboard().set_text(&c.translation);
                    c.set_status("Перевод скопирован.", false);
                }
                if matches!(action, Action::CopyHide) {
                    self.hide();
                }
            }
            Action::Paste => {
                self.source.grab_focus();
                buffer(&self.source).paste_clipboard(&clipboard(), None, true);
            }
            Action::Settings | Action::Key => {
                self.modal.set(true);
                self.save_geometry();
                settings::show(self, matches!(action, Action::Key));
                self.modal.set(false);
                self.refresh();
            }
            Action::About => {
                self.modal.set(true);
                self.about();
                self.modal.set(false);
            }
            Action::Quit => {
                self.save_geometry();
                self.flush();
                self.controller.borrow_mut().cancel();
                gtk::main_quit();
                return;
            }
        }
        self.render();
    }

    fn authorize(&self, parent: &impl IsA<gtk::Window>, model: &llm::Model, force: bool) -> bool {
        if !force && !self.controller.borrow().needs_consent(model) {
            return true;
        }
        let name = Controller::connection_label(model);
        let msg = format!("{name}\n\nПо этому адресу будут передаваться запросы и, если указан, API-ключ. Разрешение действует только до изменения настроек или выхода.");
        if !confirm(parent, "Доверяете этому подключению?", &msg, "Разрешить")
        {
            return false;
        }
        self.controller.borrow_mut().approve(model);
        true
    }

    fn choose(&self) {
        if self.populating.get() {
            return;
        }
        {
            let mut controller = self.controller.borrow_mut();
            let s = &mut controller.config.settings;
            if let Some(i) = self.model.active() {
                s.models.current = s.models.available.get(i as usize).map(config::Model::key);
            }
            if let Some(i) = self.language.active() {
                if let Some(value) = s.languages.available.get(i as usize) {
                    s.languages.current.clone_from(value);
                }
            }
            if let Some(i) = self.prompt.active() {
                s.prompts.current = s.prompts.available.get(i as usize).cloned();
            }
        }
        self.model_hint();
        self.schedule();
    }

    fn model_hint(&self) {
        for box_ in [&self.language, &self.model, &self.prompt] {
            box_.set_tooltip_text(box_.active_text().as_deref());
        }
        let c = self.controller.borrow();
        let needs_key = !c.demo
            && c.current_model().is_some_and(|model| {
                model.access_token.is_empty()
                    && !(model.provider.eq_ignore_ascii_case("Custom")
                        && llm::is_loopback(&model.api_endpoint))
            });
        self.key.set_visible(needs_key);
    }

    fn refresh(&self) {
        self.populating.set(true);
        let s = self.controller.borrow().config.settings.clone();
        for combo in [&self.language, &self.prompt, &self.model] {
            combo.remove_all();
        }
        for item in &s.languages.available {
            self.language.append_text(item);
        }
        for item in &s.prompts.available {
            self.prompt.append_text(&item.name);
        }
        for item in &s.models.available {
            self.model
                .append_text(&format!("{} · {}", item.provider, item.model_name));
        }
        self.language.set_active(
            s.languages
                .available
                .iter()
                .position(|v| v == &s.languages.current)
                .map(|i| i as u32),
        );
        self.prompt.set_active(
            s.prompts
                .available
                .iter()
                .position(|v| Some(v) == s.current_prompt())
                .map(|i| i as u32),
        );
        self.model.set_active(
            s.models
                .available
                .iter()
                .position(|v| Some(v) == s.current_model())
                .map(|i| i as u32),
        );
        self.populating.set(false);
        self.model_hint();
        self.font();
        if let Some(style) = gtk::Settings::default() {
            let dark = match s.theme.mode.as_str() {
                "dark" => true,
                "light" => false,
                _ => self.system_dark,
            };
            style.set_gtk_application_prefer_dark_theme(dark);
        }
        let shortcut = &s.hotkey;
        let message = if self.controller.borrow().demo {
            "Демо без сети  ·  Ctrl+Enter для перевода".into()
        } else if let Err(err) = self.bind_hotkey(shortcut) {
            err
        } else if shortcut.key.is_empty() {
            "Ctrl+Enter для перевода  ·  Ctrl+Shift+Y скопировать и скрыть".into()
        } else {
            let mut keys = shortcut
                .modifiers
                .iter()
                .map(|s| match s.to_ascii_lowercase().as_str() {
                    "ctrl" | "control" => "Ctrl",
                    "shift" => "Shift",
                    "alt" | "option" => "Alt",
                    _ => "Super",
                })
                .collect::<Vec<_>>();
            keys.push(&shortcut.key);
            format!(
                "Ctrl+Enter для перевода  ·  {} вставить выделенное",
                keys.join("+")
            )
        };
        self.shortcut.set_text(&message);
        self.shortcut.set_tooltip_text(Some(&message));
        self.render();
    }

    fn bind_hotkey(&self, shortcut: &Hotkey) -> Result<(), String> {
        if let Some(desk) = self.desktop.borrow_mut().as_mut() {
            desk.set_hotkey(&shortcut.modifiers, &shortcut.key)?;
        }
        Ok(())
    }

    fn font(&self) {
        let c = self.controller.borrow();
        let font = &c.config.settings.font;
        let family = font
            .family
            .chars()
            .filter(|c| !c.is_control())
            .collect::<String>()
            .replace('\\', "\\\\")
            .replace('"', "\\\"");
        let css = format!(
            "textview {{ font-family: \"{family}\", sans-serif; font-size: {}pt; }}",
            font.size.clamp(8, 72)
        );
        let _ = self.css.load_from_data(css.as_bytes());
    }

    fn zoom(&self, step: i32) {
        if step == 0 {
            return;
        }
        {
            let mut c = self.controller.borrow_mut();
            let size = &mut c.config.settings.font.size;
            *size = (*size + step).clamp(8, 72);
        }
        self.font();
        self.schedule();
    }

    fn render(&self) {
        let c = self.controller.borrow();
        let busy = c.is_busy();
        let len = c.translation.len();
        let was = self.rendered.replace(len);
        let buf = buffer(&self.result);
        if len == 0 {
            if was != 0 {
                buf.set_text("");
            }
        } else if busy && was < len && c.translation.is_char_boundary(was) {
            // Only append newly received chunks; keep user selection and scroll.
            buf.insert(&mut buf.end_iter(), &c.translation[was..]);
        } else if !busy && (was != len || content(&self.result) != c.translation) {
            buf.set_text(&c.translation);
        }
        self.copy.set_sensitive(len > 0);
        self.copy_hide.set_sensitive(len > 0);
        self.clear
            .set_sensitive(len > 0 || buffer(&self.source).char_count() > 0);
        self.status.set_text(&c.status);
        self.status.set_tooltip_text(Some(&c.status));
        if c.is_error {
            self.status.style_context().add_class("error");
        } else {
            self.status.style_context().remove_class("error");
        }
        self.spinner.set_visible(busy);
        if busy {
            self.spinner.start();
            self.primary.set_label("Остановить");
            self.primary
                .set_tooltip_text(Some("Остановить перевод (Esc)"));
            self.primary
                .style_context()
                .remove_class("suggested-action");
            self.primary.style_context().add_class("destructive-action");
        } else {
            self.spinner.stop();
            self.primary.set_label("Перевести");
            self.primary
                .set_tooltip_text(Some("Перевести (Ctrl+Enter)"));
            self.primary
                .style_context()
                .remove_class("destructive-action");
            self.primary.style_context().add_class("suggested-action");
        }
    }

    fn tray(&self) -> bool {
        self.desktop
            .borrow()
            .as_ref()
            .is_some_and(Desktop::tray_available)
    }

    fn present(&self) {
        self.main.show();
        self.main.deiconify();
        self.main.present();
    }

    fn hide(&self) {
        self.save_geometry();
        self.flush();
        if self.tray() {
            self.main.hide();
        } else {
            self.main.iconify();
        }
    }

    fn save_geometry(&self) {
        remember_size(
            &self.main,
            &mut self.controller.borrow_mut().config.settings.window,
        );
    }

    fn schedule(&self) {
        self.save_at
            .set(Some(Instant::now() + Duration::from_millis(350)));
    }

    fn flush(&self) {
        self.save_at.set(None);
        let mut c = self.controller.borrow_mut();
        if let Err(e) = c.save_selection() {
            c.set_status(e, true);
        }
    }

    fn poll(self: &Rc<Self>) {
        let events = self.controller.borrow_mut().poll();
        for event in events {
            match event {
                Event::Changed => self.render(),
                Event::Models(id, result) => {
                    self.catalog.replace(Some((id, result)));
                }
            }
        }
        if self.modal.get() {
            return;
        }
        if self
            .save_at
            .get()
            .is_some_and(|deadline| Instant::now() >= deadline)
        {
            self.flush();
            self.render();
        }
        let actions = self
            .desktop
            .borrow_mut()
            .as_mut()
            .map(Desktop::poll)
            .unwrap_or_default();
        for event in actions {
            match event {
                DesktopEvent::Open => self.present(),
                DesktopEvent::Toggle if self.main.is_active() => self.hide(),
                DesktopEvent::Toggle => self.present(),
                DesktopEvent::Settings => {
                    self.present();
                    let weak = Rc::downgrade(self);
                    glib::idle_add_local_once(move || {
                        if let Some(ui) = weak.upgrade() {
                            ui.action(Action::Settings);
                        }
                    });
                }
                DesktopEvent::Quit => self.action(Action::Quit),
                DesktopEvent::Selection(text) => {
                    self.controller.borrow_mut().capture(text);
                    self.set_source();
                    self.render();
                    self.present();
                    self.source.grab_focus();
                }
                DesktopEvent::Error(e) => {
                    self.controller.borrow_mut().set_status(e, true);
                    self.present();
                    self.render();
                }
            }
        }
    }

    fn run(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        let timer = glib::timeout_add_local(Duration::from_millis(40), move || {
            if let Some(app) = weak.upgrade() {
                app.poll();
            }
            glib::ControlFlow::Continue
        });
        let weak = Rc::downgrade(self);
        let pulse = glib::timeout_add_local(Duration::from_millis(450), move || {
            if let Some(app) = weak.upgrade() {
                if !app.modal.get()
                    && app
                        .instance
                        .borrow_mut()
                        .as_mut()
                        .is_some_and(Instance::take_raise)
                {
                    app.present();
                }
            }
            glib::ControlFlow::Continue
        });
        gtk::main();
        timer.remove();
        pulse.remove();
    }
}

fn main() -> Result<(), String> {
    let flags: Vec<_> = std::env::args().skip(1).collect();
    let has = |arg| flags.iter().any(|f| f == arg);
    if has("--version") {
        println!("{NAME} {VERSION}");
        return Ok(());
    }
    if has("--help") || has("-h") {
        println!("{NAME} {VERSION}\n  --demo     автономный пример\n  --debug    события без текста и токенов\n  --version  версия программы\n  F1         О программе");
        return Ok(());
    }
    let c = Controller::load(has("--demo"))?;
    let instance = if c.demo {
        None
    } else {
        let Some(lock) = Instance::acquire(&c.config.settings_path).map_err(|e| e.to_string())?
        else {
            return Ok(());
        };
        Some(lock)
    };
    glib::set_application_name(NAME);
    gtk::init().map_err(|_| "Не удалось подключиться к графическому сеансу GTK.".to_owned())?;
    let app = Ui::build(c, instance, has("--debug"));
    app.run();
    Ok(())
}
