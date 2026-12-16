//! Transactional settings editor. Every page edits the same draft. An entry's
//! password field is never pre-populated; credentials only go to the .env writer.
use crate::{chooser::Chooser, model, widgets::*, Ui};
use gtk::{
    gdk, gio,
    glib::{self, Propagation},
    pango,
    prelude::*,
    ResponseType as Response,
};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};
use translator_native::{
    config::{Config, Hotkey, Model, Prompt, Settings},
    desktop,
};

const NEW: Response = Response::Other(1);
const EDIT: Response = Response::Other(2);
const REMOVE: Response = Response::Other(3);
const UP: Response = Response::Other(4);
const DOWN: Response = Response::Other(5);
const IMPORT: Response = Response::Other(6);
const EXPORT: Response = Response::Other(7);
const KEYS: &str = "A B C D E F G H I J K L M N O P Q R S T U V W X Y Z 0 1 2 3 4 5 6 7 8 9 F1 F2 F3 F4 F5 F6 F7 F8 F9 F10 F11 F12 Esc Tab Space Enter Backspace Insert Delete Home End PageUp PageDown Left Right Up Down";

pub(crate) struct Draft {
    pub settings: Settings,
    pub env: BTreeMap<String, String>,
    pub base: Config,
}

impl Draft {
    fn new(base: Config) -> Self {
        Self {
            settings: base.settings.clone(),
            env: BTreeMap::new(),
            base,
        }
    }
    fn changed(&self) -> bool {
        !self.env.is_empty() || self.settings != self.base.settings
    }
    pub fn key(&self, name: &str) -> String {
        self.env
            .get(name)
            .cloned()
            .unwrap_or_else(|| self.base.env_value(name))
    }
}

pub(crate) fn put<T>(rows: &mut Vec<T>, index: Option<usize>, value: T) {
    if let Some(i) = index {
        rows[i] = value;
    } else {
        rows.push(value);
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Page {
    Models,
    Prompts,
    Languages,
}
const PAGES: [Page; 3] = [Page::Models, Page::Prompts, Page::Languages];

impl Page {
    fn label(self) -> &'static str {
        match self {
            Self::Models => "Модели",
            Self::Prompts => "Промпты",
            Self::Languages => "Языки",
        }
    }

    fn len(self, s: &Settings) -> usize {
        match self {
            Self::Models => s.models.available.len(),
            Self::Prompts => s.prompts.available.len(),
            Self::Languages => s.languages.available.len(),
        }
    }

    fn selected(self, s: &Settings) -> Option<usize> {
        match self {
            Self::Models => s
                .models
                .available
                .iter()
                .position(|m| Some(m) == s.current_model()),
            Self::Prompts => s
                .prompts
                .available
                .iter()
                .position(|p| Some(p) == s.current_prompt()),
            Self::Languages => s
                .languages
                .available
                .iter()
                .position(|l| l == &s.languages.current),
        }
    }

    fn select(self, s: &mut Settings, index: usize) {
        match self {
            Self::Models => s.models.current = s.models.available.get(index).map(Model::key),
            Self::Prompts => s.prompts.current = s.prompts.available.get(index).cloned(),
            Self::Languages => {
                s.languages.current = s
                    .languages
                    .available
                    .get(index)
                    .cloned()
                    .unwrap_or_default()
            }
        }
    }

    fn remove(self, s: &mut Settings, i: usize) {
        match self {
            Self::Models => {
                s.models.available.remove(i);
            }
            Self::Prompts => {
                s.prompts.available.remove(i);
            }
            Self::Languages => {
                s.languages.available.remove(i);
            }
        }
        self.select(s, i.min(self.len(s).saturating_sub(1)));
    }

    fn reorder(self, s: &mut Settings, i: usize, delta: isize) {
        let Some(j) = i.checked_add_signed(delta).filter(|&j| j < self.len(s)) else {
            return;
        };
        match self {
            Self::Models => s.models.available.swap(i, j),
            Self::Prompts => s.prompts.available.swap(i, j),
            Self::Languages => s.languages.available.swap(i, j),
        }
        self.select(s, j);
    }

    fn fill(self, choice: &Chooser, draft: &Draft) {
        let s = &draft.settings;
        choice.reset();
        choice.search.set_text("");
        match self {
            Self::Models => {
                for (i, m) in s.models.available.iter().enumerate() {
                    let mode = if m.streaming {
                        "Поток"
                    } else {
                        "Целиком"
                    };
                    let details = format!("{} · {} · {mode}", m.provider, m.model_name);
                    choice.append(i, &m.model_name, &m.provider, mode, &details);
                }
            }
            Self::Prompts => {
                for (i, p) in s.prompts.available.iter().enumerate() {
                    let snippet = p.text.chars().take(280).collect::<String>();
                    choice.append(i, &p.name, &snippet, "", &snippet);
                }
            }
            Self::Languages => {
                for (i, lang) in s.languages.available.iter().enumerate() {
                    choice.append(i, lang, "", "", lang);
                }
            }
        }
        if let Some(i) = self.selected(s) {
            choice.select(i);
        }
    }

    fn panel(self, dialog: &gtk::Dialog, draft: &Draft) -> Chooser {
        let (headings, hint): (&[&str], _) = match self {
            Self::Models => (
                &["ID модели", "Провайдер", "Ответ"],
                "Поиск модели или провайдера",
            ),
            Self::Prompts => (&["Название", "Инструкция"], "Поиск по названию и тексту"),
            Self::Languages => (&["Язык перевода"], "Поиск языка"),
        };
        let table = Chooser::new(dialog, EDIT, headings, hint);
        table.area.set_margin(14);
        let buttons = row(6);
        let selected = table.tree.selection();
        for (cmd, name, icon, hint) in [
            (NEW, "Добавить", "list-add-symbolic", "Создать (Ctrl+N)"),
            (
                EDIT,
                "Изменить",
                "document-edit-symbolic",
                "Открыть редактор (Ctrl+E или двойной щелчок)",
            ),
            (
                REMOVE,
                "Удалить",
                "list-remove-symbolic",
                "Удалить выбранную строку",
            ),
            (DOWN, "", "go-down-symbolic", "Переместить ниже (Alt+↓)"),
            (UP, "", "go-up-symbolic", "Переместить выше (Alt+↑)"),
        ] {
            let b = if name.is_empty() {
                icon_button(icon, hint)
            } else {
                action(name, icon, hint)
            };
            b.connect_clicked(glib::clone!(@weak dialog => move |_| dialog.response(cmd)));
            if cmd != NEW {
                b.set_sensitive(false);
                selected.connect_changed(
                    glib::clone!(@weak b => move |v| b.set_sensitive(v.selected().is_some())),
                );
            }
            if cmd == DOWN || cmd == UP {
                buttons.pack_end(&b, false, false, 0);
            } else {
                buttons.pack_start(&b, false, false, 0);
            }
        }
        table.area.pack_start(&buttons, false, false, 0);
        table.area.pack_start(
            &note("Выделенная строка станет текущей после сохранения."),
            false,
            false,
            0,
        );
        self.fill(&table, draft);
        table
    }
}

struct SystemPage {
    area: gtk::ScrolledWindow,
    theme: gtk::ComboBoxText,
    font: gtk::FontButton,
    size: gtk::SpinButton,
    keys: Vec<(&'static str, gtk::CheckButton)>,
    key: gtk::ComboBoxText,
    minimized: gtk::CheckButton,
    tray: gtk::CheckButton,
    initial: Hotkey,
    picked_font: std::rc::Rc<std::cell::Cell<bool>>,
}

fn canonical_modifier(k: &str) -> &str {
    if ["ctrl", "control"]
        .iter()
        .any(|v| k.eq_ignore_ascii_case(v))
    {
        "ctrl"
    } else if k.eq_ignore_ascii_case("shift") {
        "shift"
    } else if k.eq_ignore_ascii_case("alt") || k.eq_ignore_ascii_case("option") {
        "alt"
    } else {
        "win"
    }
}

impl SystemPage {
    fn new(s: &Settings, tray_available: bool) -> Self {
        let body = column(10);
        body.set_margin(16);
        let area = scroll(&body, 240);
        area.set_shadow_type(gtk::ShadowType::None);
        body.pack_start(&title("Оформление"), false, false, 0);
        let layout = form();
        let theme = combo(20);
        for (k, name) in [
            ("system", "Системная"),
            ("light", "Светлая"),
            ("dark", "Тёмная"),
        ] {
            theme.append(Some(k), name);
        }
        theme.set_active_id(Some(&s.theme.mode));
        form_row(&layout, 0, "_Тема", &theme);
        let font = gtk::FontButton::new();
        font.set_title("Шрифт текста");
        font.set_level(gtk::FontChooserLevel::FAMILY);
        font.set_show_style(false);
        font.set_show_size(false);
        font.set_hexpand(true);
        let mut desc = pango::FontDescription::new();
        desc.set_family(&s.font.family);
        desc.set_size(s.font.size * pango::SCALE);
        // Font aliases (Arial on many Linux systems) may be absent from the
        // face list. Show the actual Pango fallback without rewriting a
        // portable profile unless the user explicitly picks a new family.
        let resolved = font
            .pango_context()
            .load_font(&desc)
            .map(|f| f.describe())
            .unwrap_or(desc);
        font.set_font_desc(&resolved);
        if resolved.family().as_deref() != Some(s.font.family.as_str()) {
            font.set_tooltip_text(Some(&format!(
                "В профиле: {}. Отображается системная замена.",
                s.font.family
            )));
        }
        let picked_font = std::rc::Rc::new(std::cell::Cell::new(false));
        let picked = picked_font.clone();
        font.connect_font_set(move |font| {
            picked.set(true);
            font.set_tooltip_text(None);
        });
        let size = gtk::SpinButton::with_range(8., 72., 1.);
        size.set_value(s.font.size as f64);
        size.set_numeric(true);
        let font_row = row(8);
        font_row.pack_start(&font, true, true, 0);
        font_row.pack_start(&size, false, false, 0);
        font_row.pack_start(&label("пт"), false, false, 0);
        form_row(&layout, 1, "Шрифт текста", &font_row);
        body.pack_start(&layout, false, false, 0);
        body.pack_start(
            &note("В окне перевода меняйте размер текста сочетанием Ctrl и колеса мыши."),
            false,
            false,
            0,
        );
        body.pack_start(
            &gtk::Separator::new(gtk::Orientation::Horizontal),
            false,
            false,
            3,
        );
        body.pack_start(&title("Захват выделенного текста в X11"), false, false, 0);
        let controls = row(12);
        let mut keys = vec![];
        for (id, name) in [
            ("ctrl", "Ctrl"),
            ("shift", "Shift"),
            ("alt", "Alt"),
            ("win", "Super"),
        ] {
            let toggle = gtk::CheckButton::with_label(name);
            toggle.set_active(
                s.hotkey
                    .modifiers
                    .iter()
                    .any(|m| canonical_modifier(m) == id),
            );
            controls.pack_start(&toggle, false, false, 0);
            keys.push((id, toggle));
        }
        let key = combo(14);
        key.append(Some(""), "Отключено");
        for item in KEYS.split_whitespace() {
            key.append(Some(item), item);
        }
        let active = KEYS
            .split_whitespace()
            .find(|v| v.eq_ignore_ascii_case(&s.hotkey.key))
            .unwrap_or(&s.hotkey.key);
        if !key.set_active_id(Some(active)) {
            key.append(Some(active), active);
            key.set_active_id(Some(active));
        }
        controls.pack_start(&key, true, true, 0);
        body.pack_start(&controls, false, false, 0);
        body.pack_start(
            &note("Сочетание вставляет выделение без отправки. На Wayland используйте Ctrl+V."),
            false,
            false,
            0,
        );
        body.pack_start(
            &gtk::Separator::new(gtk::Orientation::Horizontal),
            false,
            false,
            3,
        );
        body.pack_start(&title("Поведение окна"), false, false, 0);
        let minimized = gtk::CheckButton::with_label("Запускать свёрнутым");
        let tray = gtk::CheckButton::with_label("Скрывать в системный трей при закрытии");
        minimized.set_active(s.behavior.start_minimized);
        tray.set_active(s.behavior.minimize_to_tray_on_close);
        for check in [&minimized, &tray] {
            body.pack_start(check, false, false, 0);
        }
        if !tray_available {
            body.pack_start(
                &note("В этом сеансе трей недоступен. Закрытие окна завершит программу."),
                false,
                false,
                0,
            );
        }
        let mut page = Self {
            area,
            theme,
            font,
            size,
            keys,
            key,
            minimized,
            tray,
            initial: s.hotkey.clone(),
            picked_font,
        };
        page.initial = page.hotkey();
        page
    }

    fn hotkey(&self) -> Hotkey {
        Hotkey {
            modifiers: self
                .keys
                .iter()
                .filter(|(_, chk)| chk.is_active())
                .map(|(id, _)| (*id).to_string())
                .collect(),
            key: self.key.active_id().unwrap_or_default().to_string(),
        }
    }

    fn read(&self, draft: &mut Draft) {
        let s = &mut draft.settings;
        s.theme.mode = self
            .theme
            .active_id()
            .map_or_else(|| "system".to_owned(), |v| v.to_string());
        let key = self.hotkey();
        s.hotkey = if key == self.initial {
            draft.base.settings.hotkey.clone()
        } else {
            key
        };
        if self.picked_font.get() {
            if let Some(family) = self.font.font_desc().and_then(|d| d.family()) {
                s.font.family = family.to_string();
            }
        }
        s.font.size = self.size.value_as_int();
        s.behavior.start_minimized = self.minimized.is_active();
        s.behavior.minimize_to_tray_on_close = self.tray.is_active();
    }
}

struct ProfilePage {
    area: gtk::Box,
    file: gtk::Entry,
    status: gtk::Label,
}
impl ProfilePage {
    fn new(parent: &gtk::Dialog, base: &Config, demo: bool) -> Self {
        let area = column(12);
        area.set_margin(16);
        area.pack_start(&title("Профиль Translator"), false, false, 0);
        if demo {
            area.pack_start(&note("Автономный пример работает в памяти. Настройки и ключи не читаются и не записываются."), false, false, 0);
        } else {
            for (caption, path) in [
                ("Настройки", &base.settings_path),
                ("Ключи", &base.env_path),
            ] {
                area.pack_start(&label(caption), false, false, 0);
                let name = note(&path.display().to_string());
                name.set_selectable(true);
                area.pack_start(&name, false, false, 0);
            }
        }
        area.pack_start(
            &gtk::Separator::new(gtk::Orientation::Horizontal),
            false,
            false,
            4,
        );
        area.pack_start(&title("Импорт и экспорт"), false, false, 0);
        area.pack_start(&note("Можно импортировать settings.json из Python-версии. Экспорт включает сохранённые настройки, адреса API и промпты, но не ключи из .env."), false, false, 0);
        let file = field(
            "",
            "Выберите файл кнопкой ниже, введите путь или перетащите JSON",
        );
        file.drag_dest_set(
            gtk::DestDefaults::ALL,
            &[gtk::TargetEntry::new(
                "text/uri-list",
                gtk::TargetFlags::empty(),
                0,
            )],
            gdk::DragAction::COPY,
        );
        file.connect_drag_data_received(|entry, _, _, _, data, _, _| {
            if let Some(p) = data
                .uris()
                .first()
                .and_then(|uri| gio::File::for_uri(uri).path())
            {
                entry.set_text(&p.display().to_string());
            }
        });
        file.set_tooltip_text(Some("Путь: Ctrl+L. Импорт: Ctrl+I. Экспорт: Ctrl+E."));
        file.set_sensitive(!demo);
        area.pack_start(&file, false, false, 0);
        let buttons = row(8);
        for (cmd, name, ic) in [
            (IMPORT, "Импортировать…", "document-open-symbolic"),
            (EXPORT, "Экспортировать…", "document-save-as-symbolic"),
        ] {
            let button = action(name, ic, name);
            button.set_sensitive(!demo);
            button.connect_clicked(glib::clone!(@weak parent => move |_| parent.response(cmd)));
            buttons.pack_start(&button, false, false, 0);
        }
        area.pack_start(&buttons, false, false, 0);
        let status = note("");
        status.set_selectable(true);
        area.pack_start(&status, false, false, 0);
        Self { area, file, status }
    }

    fn path(&self, dlg: &gtk::Dialog, save: bool) -> Result<Option<PathBuf>, String> {
        let text = self.file.text();
        let mut p = if text.trim().is_empty() {
            let (name, action, ok) = if save {
                (
                    "Экспорт профиля",
                    gtk::FileChooserAction::Save,
                    "Экспортировать",
                )
            } else {
                ("Импорт профиля", gtk::FileChooserAction::Open, "Открыть")
            };
            let browser = gtk::FileChooserNative::new(
                Some(name),
                Some(dlg),
                action,
                Some(ok),
                Some("Отмена"),
            );
            let filter = gtk::FileFilter::new();
            filter.add_pattern("*.json");
            filter.add_pattern("*.JSON");
            filter.set_name(Some("Профили JSON"));
            browser.add_filter(filter);
            if save {
                browser.set_current_name("translator-profile.json");
            }
            browser.set_modal(true);
            let answer = if browser.run() == Response::Accept {
                browser.filename()
            } else {
                None
            };
            browser.hide();
            let Some(path) = answer else {
                return Ok(None);
            };
            path
        } else {
            PathBuf::from(text.trim())
        };
        if save && p.extension().is_none() {
            p.set_extension("json");
        }
        if !p
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("json"))
        {
            return Err("Выберите файл с расширением .json.".into());
        }
        if save
            && p.exists()
            && !confirm(dlg, "Заменить файл?", &p.display().to_string(), "Заменить")
        {
            return Ok(None);
        }
        if !save {
            if !p.is_file() {
                return Err("Файл не найден.".into());
            }
            if !confirm(dlg, "Импортировать профиль?",
                &format!("{}\nТекущие настройки и несохранённые изменения будут заменены. Файл ключей останется прежним.", p.display()), "Импортировать") {
                return Ok(None);
            }
        }
        Ok(Some(p))
    }
}

fn edit_text(dlg: &gtk::Dialog, draft: &mut Draft, page: Page, pos: Option<usize>) -> bool {
    let is_prompt = page == Page::Prompts;
    let heading = match (is_prompt, pos.is_some()) {
        (true, true) => "Изменить промпт",
        (true, false) => "Новый промпт",
        (false, true) => "Изменить язык",
        (false, false) => "Новый язык",
    };
    let dialog = dialog(
        dlg,
        heading,
        if pos.is_some() {
            "Применить"
        } else {
            "Добавить"
        },
    );
    dialog.set_default_size(
        if is_prompt { 620 } else { 410 },
        if is_prompt { 384 } else { -1 },
    );
    let s = &mut draft.settings;
    let (old, initial) = match pos {
        Some(i) if is_prompt => (
            s.prompts.available[i].name.clone(),
            s.prompts.available[i].text.clone(),
        ),
        Some(i) => (s.languages.available[i].clone(), String::new()),
        None => (String::new(), String::new()),
    };
    let name = field(
        &old,
        if is_prompt {
            "Название промпта"
        } else {
            "Название языка"
        },
    );
    name.set_activates_default(!is_prompt);
    let body = dialog.content_area();
    body.pack_start(
        &title(if is_prompt {
            "Название промпта"
        } else {
            "Язык перевода"
        }),
        false,
        false,
        0,
    );
    body.pack_start(&name, false, false, 0);
    let text = editor(true);
    if is_prompt {
        body.pack_start(&title("Системная инструкция"), false, false, 0);
        buffer(&text).set_text(&initial);
        body.pack_start(&scroll(&text, 140), true, true, 0);
        body.pack_start(
            &note("Вместо {language} будет подставлен выбранный язык."),
            false,
            false,
            0,
        );
    }
    dialog.connect_key_press_event(|d, e| {
        if e.state().contains(gdk::ModifierType::CONTROL_MASK)
            && e.keyval() == gdk::keys::constants::Return
        {
            d.response(Response::Ok);
            Propagation::Stop
        } else {
            Propagation::Proceed
        }
    });
    dialog.show_all();
    name.grab_focus();
    name.select_region(0, -1);
    let changed = loop {
        let answer = dialog.run();
        let value = name.text();
        let new_text = content(&text);
        if answer != Response::Ok {
            if (value.as_str() != old || new_text != initial)
                && !confirm(
                    &dialog,
                    "Отменить изменения?",
                    "Изменения в редакторе будут потеряны.",
                    "Отменить изменения",
                )
            {
                continue;
            }
            break false;
        }
        let value = value.trim();
        if value.is_empty() || (is_prompt && new_text.trim().is_empty()) {
            error(&dialog, "Заполните название и текст.");
            continue;
        }
        let duplicate = if is_prompt {
            s.prompts
                .available
                .iter()
                .enumerate()
                .any(|(i, p)| Some(i) != pos && p.name.to_lowercase() == value.to_lowercase())
        } else {
            s.languages
                .available
                .iter()
                .enumerate()
                .any(|(i, l)| Some(i) != pos && l.to_lowercase() == value.to_lowercase())
        };
        if duplicate {
            error(&dialog, "Такое название уже есть.");
            continue;
        }
        if is_prompt {
            put(
                &mut s.prompts.available,
                pos,
                Prompt {
                    name: value.into(),
                    text: new_text,
                },
            );
        } else {
            put(&mut s.languages.available, pos, value.into());
        }
        page.select(s, pos.unwrap_or_else(|| page.len(s) - 1));
        break true;
    };
    dialog.close();
    changed
}

fn save(ui: &Ui, draft: &Draft) -> Result<(), String> {
    let s = &draft.settings;
    if s.languages.available.is_empty() {
        return Err("Добавьте хотя бы один язык.".into());
    }
    if s.font.family.trim().is_empty() {
        return Err("Укажите шрифт текста.".into());
    }
    let old = &draft.base.settings.hotkey;
    let changed = &s.hotkey != old;
    if changed {
        desktop::validate_shortcut(&s.hotkey.modifiers, &s.hotkey.key)?;
        ui.bind_hotkey(&s.hotkey)?;
    }
    let result = ui.controller.borrow_mut().save(s.clone(), &draft.env);
    if result.is_err() && changed {
        let _ = ui.bind_hotkey(old);
    }
    if result.is_ok() {
        ui.save_at.set(None);
    }
    result
}

fn import(ui: &Ui, draft: &Draft, path: &Path) -> Result<(), String> {
    // Try a changed global binding before committing the imported profile.
    let mut staged = draft.base.clone();
    staged.import(path)?;
    let old = &draft.base.settings.hotkey;
    let new = &staged.settings.hotkey;
    if old != new {
        desktop::validate_shortcut(&new.modifiers, &new.key)?;
        ui.bind_hotkey(new)?;
    }
    let result = ui.controller.borrow_mut().import(path);
    if result.is_err() && old != new {
        let _ = ui.bind_hotkey(old);
    }
    if result.is_ok() {
        ui.save_at.set(None);
    }
    result
}

fn shortcuts(
    dialog: &gtk::Dialog,
    notebook: &gtk::Notebook,
    path: &gtk::Entry,
    lists: &[Chooser; 3],
) {
    let searches = lists.each_ref().map(|c| c.search.downgrade());
    dialog.connect_key_press_event(
        glib::clone!(@weak notebook, @weak path => @default-return Propagation::Proceed, move |dialog, e| {
            use gdk::keys::constants as key;
            let ctrl = e.state().contains(gdk::ModifierType::CONTROL_MASK);
            let alt = e.state().contains(gdk::ModifierType::MOD1_MASK);
            let page = notebook.current_page().unwrap_or_default();
            let cmd = match e.keyval() {
                key::s if ctrl => Response::Ok,
                key::l if ctrl && page == 4 => {
                    path.grab_focus();
                    path.select_region(0,-1);
                    return Propagation::Stop;
                },
                key::f if ctrl && page < 3 => {
                    if let Some(search) = searches[page as usize].upgrade() {
                        search.grab_focus();
                        search.select_region(0,-1);
                    }
                    return Propagation::Stop;
                },
                key::Delete if ctrl && page < 3 => REMOVE,
                key::n if ctrl && page < 3 => NEW,
                key::e if ctrl && page < 3 => EDIT,
                key::Up if alt && page < 3 => UP,
                key::Down if alt && page < 3 => DOWN,
                key::i if ctrl && page == 4 => IMPORT,
                key::e if ctrl && page == 4 => EXPORT,
                k if alt && (key::_1..=key::_5).contains(&k) => {
                    notebook.set_current_page(Some(*k - *key::_1));
                    return Propagation::Stop;
                }
                _ => return Propagation::Proceed,
            };
            dialog.response(cmd);
            Propagation::Stop
        }),
    );
}

pub(crate) fn show(ui: &Ui, edit_active: bool) {
    let mut draft = Draft::new(ui.controller.borrow().config.clone());
    let demo = ui.controller.borrow().demo;
    let dlg = dialog(&ui.main, "Настройки", "Сохранить");
    restore_size(&dlg, &draft.settings.settings_window, (590, 455));
    let notebook = gtk::Notebook::new();
    notebook.set_scrollable(true);
    let lists = PAGES.map(|page| {
        let table = page.panel(&dlg, &draft);
        notebook.append_page(&table.area, Some(&label(page.label())));
        table
    });
    let system = SystemPage::new(&draft.settings, ui.tray());
    notebook.append_page(&system.area, Some(&label("Приложение")));
    let profile = ProfilePage::new(&dlg, &draft.base, demo);
    notebook.append_page(&profile.area, Some(&label("Профиль")));
    dlg.content_area().pack_start(&notebook, true, true, 0);
    shortcuts(&dlg, &notebook, &profile.file, &lists);
    dlg.show_all();
    if edit_active {
        let index = Page::Models.selected(&draft.settings);
        if model::edit(ui, &dlg, &mut draft, index) {
            Page::Models.fill(&lists[0], &draft);
        }
    }
    loop {
        let answer = dlg.run();
        system.read(&mut draft);
        for (page, table) in PAGES.into_iter().zip(&lists) {
            if let Some(i) = table.selected() {
                if Some(i) != page.selected(&draft.settings) {
                    page.select(&mut draft.settings, i);
                }
            }
        }
        match answer {
            Response::Ok => {
                remember_size(&dlg, &mut draft.settings.settings_window);
                match save(ui, &draft) {
                    Ok(()) => break,
                    Err(e) => error(&dlg, &e),
                }
            }
            IMPORT | EXPORT if !demo => {
                if answer == EXPORT && draft.changed() {
                    error(
                        &dlg,
                        "Сначала сохраните изменения, затем экспортируйте профиль.",
                    );
                    continue;
                }
                let path = match profile.path(&dlg, answer == EXPORT) {
                    Ok(Some(p)) => p,
                    Ok(None) => continue,
                    Err(e) => {
                        error(&dlg, &e);
                        continue;
                    }
                };
                if answer == IMPORT {
                    match import(ui, &draft, &path) {
                        Ok(()) => break,
                        Err(e) => error(&dlg, &e),
                    }
                } else {
                    let result = ui.controller.borrow().export(&path);
                    match result {
                        Ok(()) => profile
                            .status
                            .set_text(&format!("Экспортировано без ключей: {}", path.display())),
                        Err(e) => error(&dlg, &e),
                    }
                }
            }
            NEW | EDIT | REMOVE | UP | DOWN => {
                let current = notebook.current_page().unwrap_or_default() as usize;
                let Some(&page) = PAGES.get(current) else {
                    continue;
                };
                let table = &lists[current];
                let chosen = table.selected();
                if answer != NEW && chosen.is_none() {
                    continue;
                }
                let i = chosen.unwrap_or_default();
                match answer {
                    NEW | EDIT => {
                        let pos = (answer == EDIT).then_some(i);
                        let applied = if page == Page::Models {
                            model::edit(ui, &dlg, &mut draft, pos)
                        } else {
                            edit_text(&dlg, &mut draft, page, pos)
                        };
                        if !applied {
                            continue;
                        }
                    }
                    REMOVE => {
                        if !confirm(
                            &dlg,
                            "Удалить выбранную строку?",
                            &table.selected_name().unwrap_or_default(),
                            "Удалить",
                        ) {
                            continue;
                        }
                        page.remove(&mut draft.settings, i);
                    }
                    UP | DOWN => {
                        page.reorder(&mut draft.settings, i, if answer == UP { -1 } else { 1 })
                    }
                    _ => unreachable!(),
                }
                page.fill(table, &draft);
                table.tree.grab_focus();
            }
            _ => {
                if !draft.changed()
                    || confirm(
                        &dlg,
                        "Закрыть без сохранения?",
                        "Несохранённые изменения настроек будут потеряны.",
                        "Не сохранять",
                    )
                {
                    break;
                }
            }
        }
    }
    dlg.close();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selections_follow_all_reordered_lists_and_empty_list() {
        let mut s = Settings::default();
        for page in PAGES {
            page.select(&mut s, 0);
            page.reorder(&mut s, 0, 1);
            assert_eq!(page.selected(&s), Some(1));
            page.reorder(&mut s, 1, -1);
            assert_eq!(page.selected(&s), Some(0));
            while page.len(&s) > 0 {
                page.remove(&mut s, 0);
            }
            assert_eq!(page.selected(&s), None);
        }
    }
}
