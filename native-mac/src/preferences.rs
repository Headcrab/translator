//! Transactional preferences. Each page keeps its controls alive until the
//! window closes; switching tabs never writes credentials or discards an edit.
use crate::{widgets::*, Action, Delegate};
use objc2::{rc::Retained as R, MainThreadOnly};
use objc2_app_kit::*;
use objc2_foundation::{NSArray, NSRange};
use std::path::PathBuf;
use translator_native::{
    config::{Hotkey, Model, Prompt, Provider, Settings},
    desktop::{self, Desktop},
    llm::ModelInfo,
    Controller, VERSION,
};
use translator_rs::{Draft, Kind, ModelFields};

struct Row {
    menu: R<NSPopUpButton>,
    add: R<NSButton>,
    remove: R<NSButton>,
    up: R<NSButton>,
    down: R<NSButton>,
}
impl Row {
    fn new(d: &Delegate, page: &NSView, name: &str) -> Self {
        let w = page.bounds().size.width;
        let menu = popup(page, name, 0., 2., w - 221., TOP | WIDTH);
        bind(&menu, d, Action::Row);
        let tool = |title: &str, symbol: &str, x: f64, action: Action| {
            let b = button(d, title, action);
            if let Some(icon) = NSImage::imageWithSystemSymbolName_accessibilityDescription(
                &ns(symbol),
                Some(&ns(title)),
            ) {
                b.setImage(Some(&icon));
                b.setImagePosition(NSCellImagePosition::ImageOnly);
            }
            b.setToolTip(Some(&ns(title)));
            b.setAccessibilityLabel(Some(&ns(title)));
            put(page, &b, w - x, 0., 50., 30., TOP | RIGHT);
            b
        };
        Self {
            menu,
            add: tool("Добавить", "plus", 206., Action::Add),
            remove: tool("Удалить", "minus", 154., Action::Remove),
            up: tool("Выше", "chevron.up", 101., Action::Up),
            down: tool("Ниже", "chevron.down", 49., Action::Down),
        }
    }
    fn refresh(&self, draft: &Draft, kind: Kind) {
        let active = draft.active(kind);
        let count = draft.count(kind);
        items(&self.menu, draft.titles(kind), active.unwrap_or(count));
        self.add.setEnabled(active.is_some());
        self.remove
            .setEnabled(count > 0 && !(kind == Kind::Languages && count == 1 && active.is_some()));
        self.up.setEnabled(active.is_some_and(|i| i > 0));
        self.down.setEnabled(active.is_some_and(|i| i + 1 < count));
    }
}

struct ModelEditor {
    provider: R<NSPopUpButton>,
    provider_name: String,
    id: R<NSTextField>,
    streaming: R<NSButton>,
    url: R<NSTextField>,
    variable: R<NSTextField>,
    token: R<NSSecureTextField>,
    folder: R<NSTextField>,
    folder_label: R<NSTextField>,
    load: R<NSButton>,
    search: R<NSSearchField>,
    catalog: R<NSPopUpButton>,
    details: R<NSTextField>,
    choices: Vec<ModelInfo>,
    filtered: Vec<usize>,
    serial: u64,
    pending: Option<u64>,
    linked: Option<Provider>,
}
impl ModelEditor {
    fn new(d: &Delegate, page: &NSView, settings: &Settings) -> Self {
        let w = page.bounds().size.width;
        caption(page, "Провайдер", 2., 45., 165., TOP);
        let provider = popup(page, "Провайдер", 0., 62., 172., TOP);
        let mut options: Vec<_> = settings.providers.keys().cloned().collect();
        for m in &settings.models.available {
            if !options.contains(&m.provider) {
                options.push(m.provider.clone());
            }
        }
        if !options.iter().any(|p| p.eq_ignore_ascii_case("Custom")) {
            options.push("Custom".to_string());
        }
        options.sort();
        items(&provider, options, 0);
        bind(&provider, d, Action::Provider);
        caption(page, "Идентификатор модели", 190., 45., 300., TOP);
        let id = field(page, "ID модели", 190., 64., w - 190., TOP | WIDTH);
        let streaming = check(
            page,
            "Показывать перевод по мере поступления текста",
            0.,
            96.,
            510.,
        );

        caption(
            page,
            "Адрес API · общий для всех моделей провайдера",
            2.,
            128.,
            w - 2.,
            TOP | WIDTH,
        );
        let url = field(
            page,
            "Стандартный адрес провайдера",
            0.,
            147.,
            w,
            TOP | WIDTH,
        );
        caption(page, "Переменная ключа", 2., 181., 174., TOP);
        let variable = field(page, "OPENAI_API_KEY", 0., 200., 186., TOP);
        caption(page, "Новый API-ключ", 201., 181., 195., TOP);
        let token = NSSecureTextField::new(d.mtm());
        token.setUsesSingleLineMode(true);
        token.setAccessibilityLabel(Some(&ns("Новый API-ключ")));
        put(page, &token, 200., 200., w - 380., 23., TOP | WIDTH);
        let folder_label = caption(page, "Folder ID", w - 164., 181., 163., TOP | RIGHT);
        let folder = field(page, "Каталог Яндекса", w - 166., 200., 166., TOP | RIGHT);
        hint(page,"Оставьте поле ключа пустым, чтобы сохранить прежний. Новый ключ запишется в локальный .env только после сохранения.",2.,233.,w-4.,34.,TOP|WIDTH);

        heading(page, "Каталог моделей", 2., 279., 180.);
        let load = button(d, "Получить список", Action::Catalog);
        put(page, &load, w - 164., 271., 168., 30., TOP | RIGHT);
        let search = NSSearchField::new(d.mtm());
        search.setSendsSearchStringImmediately(true);
        search.setSendsWholeSearchString(false);
        search.setPlaceholderString(Some(&ns("Поиск в каталоге")));
        search.setAccessibilityLabel(Some(&ns("Поиск в каталоге")));
        search.setMaximumRecents(0);
        bind(&search, d, Action::FindCatalog);
        put(page, &search, 0., 311., 186., 24., TOP);
        let catalog = popup(
            page,
            "Модель из каталога",
            198.,
            309.,
            w - 196.,
            TOP | WIDTH,
        );
        bind(&catalog, d, Action::CatalogPick);
        let details = hint(
            page,
            "",
            2.,
            346.,
            w - 4.,
            page.bounds().size.height - 352.,
            FILL,
        );
        Self {
            provider,
            provider_name: String::new(),
            id,
            streaming,
            url,
            variable,
            token,
            folder,
            folder_label,
            load,
            search,
            catalog,
            details,
            choices: Vec::new(),
            filtered: Vec::new(),
            serial: 0,
            pending: None,
            linked: None,
        }
    }

    fn fields(&self) -> ModelFields {
        ModelFields {
            model: Model {
                provider: picked(&self.provider),
                model_name: self.id.stringValue().to_string(),
                streaming: self.streaming.state() == 1,
            },
            link: Provider {
                access_token_env: self.variable.stringValue().to_string(),
                api_endpoint: self.url.stringValue().to_string(),
                folder_id: self.folder.stringValue().to_string(),
            },
        }
    }

    fn connection(&mut self, value: &ModelFields, c: &Controller, draft: &Draft) {
        let p = &value.link;
        self.provider_name.clone_from(&value.model.provider);
        self.provider
            .selectItemWithTitle(&ns(&value.model.provider));
        self.variable.setStringValue(&ns(&p.access_token_env));
        self.url.setStringValue(&ns(&p.api_endpoint));
        self.folder.setStringValue(&ns(&p.folder_id));
        // Never reveal or transfer an old key when changing provider.
        self.token.setStringValue(&ns(""));
        let saved = !draft.secret(&c.config, &p.access_token_env).is_empty();
        self.token.setPlaceholderString(Some(&ns(if saved {
            "Ключ уже задан"
        } else {
            "Не задан"
        })));
        let hide = !value.model.provider.eq_ignore_ascii_case("Yandex");
        self.folder.setHidden(hide);
        self.folder_label.setHidden(hide);
        let mut frame = self.token.frame();
        frame.size.width = self.url.bounds().size.width - if hide { 200. } else { 380. };
        self.token.setFrame(frame);
        self.reset_catalog();
    }

    fn update(&mut self, c: &Controller, draft: &Draft) {
        let value = draft.model_fields();
        self.connection(&value, c, draft);
        self.id.setStringValue(&ns(&value.model.model_name));
        self.streaming.setState(value.model.streaming as isize);
    }

    fn reset_catalog(&mut self) {
        self.linked = None;
        self.pending = None;
        self.choices.clear();
        self.filtered.clear();
        self.search.setStringValue(&ns(""));
        self.search.setEnabled(false);
        self.catalog.setEnabled(false);
        self.load.setTitle(&ns("Получить список"));
        self.load.setTag(Action::Catalog as isize);
        items(&self.catalog, ["Список не загружен"], 0);
        update_status(
            &self.details,
            "Можно ввести ID вручную. Каталог запрашивается только по кнопке.",
            false,
        );
    }

    fn change_provider(&mut self, c: &mut Controller, draft: &Draft) {
        let mut value = self.fields();
        if value.model.provider == self.provider_name {
            return;
        }
        if (!self.token.stringValue().is_empty()
            || value.link != draft.provider(&self.provider_name))
            && !confirm(
                self.provider.mtm(),
                "Сменить провайдера?",
                "Несохранённые изменения подключения будут сброшены. Ключ не переносится.",
                "Сменить",
            )
        {
            self.provider.selectItemWithTitle(&ns(&self.provider_name));
            return;
        }
        c.cancel_catalog();
        value.link = draft.provider(&value.model.provider);
        self.connection(&value, c, draft);
    }

    fn fetch(&mut self, c: &mut Controller, draft: &Draft) -> Result<(), String> {
        if c.demo {
            return Err("В демонстрационном режиме сетевые запросы отключены.".into());
        }
        let fields = self.fields();
        let raw = self.token.stringValue().to_string();
        let secret = if raw.is_empty() {
            draft.secret(&c.config, &fields.link.access_token_env)
        } else {
            raw.clone()
        };
        let req = fields.catalog_request(&secret)?;
        let env_changed = !req.access_token.is_empty()
            && raw.is_empty()
            && c.config
                .settings
                .providers
                .get(&req.provider)
                .is_none_or(|p| p.access_token_env != fields.link.access_token_env.trim());
        authorize(self.provider.mtm(), c, &req, true, env_changed)?;
        self.reset_catalog();
        self.serial = self.serial.wrapping_add(1);
        let id = self.serial;
        c.list_models(id, req)?;
        self.linked = Some(fields.link);
        self.pending = Some(id);
        self.load.setTitle(&ns("Отменить"));
        self.load.setTag(Action::CancelCatalog as isize);
        update_status(&self.details, "Получаю каталог…", false);
        Ok(())
    }

    fn loaded(&mut self, id: u64, result: Result<Vec<ModelInfo>, String>) {
        if self.pending != Some(id) {
            return;
        }
        if self.linked.as_ref() != Some(&self.fields().link) {
            self.reset_catalog();
            update_status(
                &self.details,
                "Адрес или параметры изменились. Запросите каталог заново.",
                false,
            );
            return;
        }
        self.pending = None;
        self.load.setTitle(&ns("Получить список"));
        self.load.setTag(Action::Catalog as isize);
        match result {
            Err(e) => update_status(&self.details, &e, true),
            Ok(rows) => {
                self.choices = rows;
                self.search.setEnabled(!self.choices.is_empty());
                self.filter();
            }
        }
    }

    fn filter(&mut self) {
        let query = self.search.stringValue().to_string().to_lowercase();
        self.filtered = self
            .choices
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                format!("{} {}", r.name, r.model_name)
                    .to_lowercase()
                    .contains(query.trim())
            })
            .map(|(i, _)| i)
            .collect();
        let labels =
            std::iter::once("Выберите модель…".to_string()).chain(self.filtered.iter().map(|&i| {
                let r = &self.choices[i];
                if r.name.is_empty() || r.name == r.model_name {
                    r.model_name.clone()
                } else {
                    format!("{} · {}", r.name, r.model_name)
                }
            }));
        items(&self.catalog, labels, 0);
        self.catalog.setEnabled(!self.filtered.is_empty());
        update_status(
            &self.details,
            &format!("Найдено: {} из {}", self.filtered.len(), self.choices.len()),
            false,
        );
    }
    fn select_catalog(&mut self) {
        if self.linked.as_ref() != Some(&self.fields().link) {
            self.reset_catalog();
            return;
        }
        if let Some(i) = pick(&self.catalog)
            .checked_sub(1)
            .and_then(|n| self.filtered.get(n))
        {
            let value = &self.choices[*i];
            self.id.setStringValue(&ns(&value.model_name));
            update_status(&self.details, &value.description, false);
        }
    }
}

struct System {
    theme: R<NSPopUpButton>,
    font: R<NSPopUpButton>,
    size: R<NSPopUpButton>,
    mods: Vec<R<NSButton>>,
    key: R<NSPopUpButton>,
    start: R<NSButton>,
    tray: R<NSButton>,
    initial: Hotkey,
}
const KEYS:&str="A B C D E F G H I J K L M N O P Q R S T U V W X Y Z 0 1 2 3 4 5 6 7 8 9 F1 F2 F3 F4 F5 F6 F7 F8 F9 F10 F11 F12 Esc Tab Space Enter Backspace Insert Delete Home End PageUp PageDown Left Right Up Down";
const MODS: [&str; 4] = ["ctrl", "shift", "alt", "win"];
fn canonical(s: &str) -> String {
    match s.to_lowercase().as_str() {
        "control" => "ctrl".into(),
        "option" => "alt".into(),
        "cmd" | "command" | "super" | "meta" | "windows" => "win".into(),
        other => other.into(),
    }
}
impl System {
    fn new(page: &NSView, s: &Settings) -> Self {
        let w = page.bounds().size.width;
        heading(page, "Оформление", 2., 4., 200.);
        caption(page, "Тема", 2., 35., 144., TOP);
        let theme = popup(page, "Тема", 0., 55., 155., TOP);
        items(
            &theme,
            ["Системная", "Светлая", "Тёмная"],
            match s.theme.mode.as_str() {
                "light" => 1,
                "dark" => 2,
                _ => 0,
            },
        );
        caption(page, "Шрифт текста", 176., 35., 210., TOP);
        let font = popup(page, "Шрифт текста", 174., 55., w - 291., TOP | WIDTH);
        let mut fonts: Vec<String> = NSFontManager::sharedFontManager(page.mtm())
            .availableFontFamilies()
            .iter()
            .map(|s| s.to_string())
            .collect();
        fonts.insert(0, "Системный".into());
        if !fonts.contains(&s.font.family) {
            fonts.push(s.font.family.clone());
        }
        let pos = fonts.iter().position(|x| x == &s.font.family).unwrap_or(0);
        items(&font, fonts, pos);
        caption(page, "Размер, пт", w - 96., 35., 96., TOP | RIGHT);
        let size = popup(page, "Размер шрифта", w - 98., 55., 100., TOP | RIGHT);
        items(
            &size,
            (8..=72).map(|x| x.to_string()),
            (s.font.size.clamp(8, 72) - 8) as usize,
        );
        hint(
            page,
            "В окне перевода: ⌘+ и ⌘− или ⌘ и колесо мыши.",
            2.,
            92.,
            w - 4.,
            28.,
            TOP | WIDTH,
        );
        heading(page, "Захват выделенного текста", 2., 137., 310.);
        let mut mods = Vec::new();
        for (i, (name, x, width)) in [
            ("⌃ Control", 0., 104.),
            ("⇧ Shift", 113., 83.),
            ("⌥ Option", 210., 106.),
            ("⌘ Command", 325., 135.),
        ]
        .into_iter()
        .enumerate()
        {
            let b = check(page, name, x, 172., width);
            b.setState(s.hotkey.modifiers.iter().any(|x| canonical(x) == MODS[i]) as isize);
            mods.push(b);
        }
        let key = popup(page, "Горячая клавиша", 470., 170., 154., TOP);
        let mut options = vec!["Отключено".to_string()];
        options.extend(KEYS.split_whitespace().map(str::to_string));
        if !s.hotkey.key.is_empty()
            && !options
                .iter()
                .any(|x| x.eq_ignore_ascii_case(&s.hotkey.key))
        {
            options.push(s.hotkey.key.clone());
        }
        let pos = options
            .iter()
            .position(|x| x.eq_ignore_ascii_case(&s.hotkey.key))
            .unwrap_or(0);
        items(&key, options, pos);
        hint(page,"Выделенный текст только вставляется. Для отправки нужны кнопка «Перевести» или ⌘↩. Для захвата в других программах разрешите Универсальный доступ в настройках macOS.",2.,209.,w-4.,58.,TOP|WIDTH);
        heading(page, "Поведение окна", 2., 274., 240.);
        let start = check(page, "Запускать свёрнутым", 0., 305., w - 4.);
        let tray = check(
            page,
            "При закрытии оставлять приложение в строке меню",
            0.,
            337.,
            w - 4.,
        );
        start.setState(s.behavior.start_minimized as isize);
        tray.setState(s.behavior.minimize_to_tray_on_close as isize);
        Self {
            theme,
            font,
            size,
            mods,
            key,
            start,
            tray,
            initial: s.hotkey.clone(),
        }
    }

    fn read(&self, s: &mut Settings) {
        s.theme.mode = ["system", "light", "dark"]
            .get(pick(&self.theme))
            .unwrap_or(&"system")
            .to_string();
        s.font.family = picked(&self.font);
        s.font.size = pick(&self.size) as i32 + 8;
        s.behavior.start_minimized = self.start.state() == 1;
        s.behavior.minimize_to_tray_on_close = self.tray.state() == 1;
        let key = if pick(&self.key) == 0 {
            String::new()
        } else {
            picked(&self.key)
        };
        let mods: Vec<_> = self
            .mods
            .iter()
            .enumerate()
            .filter(|(_, b)| b.state() == 1)
            .map(|(i, _)| MODS[i].to_string())
            .collect();
        let same = self.initial.key.eq_ignore_ascii_case(&key)
            && MODS.iter().all(|n| {
                mods.iter().any(|x| x == n)
                    == self.initial.modifiers.iter().any(|x| canonical(x) == *n)
            });
        if !same {
            s.hotkey = Hotkey {
                modifiers: mods,
                key,
            };
        }
    }
}

pub(super) struct Preferences {
    pub window: R<NSWindow>,
    original: Settings,
    draft: Draft,
    tabs: R<NSSegmentedControl>,
    pages: Vec<R<NSView>>,
    rows: Vec<Row>,
    model: ModelEditor,
    prompt_name: R<NSTextField>,
    prompt_text: R<NSTextView>,
    language: R<NSTextField>,
    system: System,
    feedback: R<NSTextField>,
}

impl Preferences {
    pub fn new(d: &Delegate, c: &Controller) -> Self {
        let s = &c.config.settings;
        let window = window(d, "Настройки", &s.settings_window, (722., 564.));
        let view = window.contentView().expect("preferences content");
        let (w, h) = (view.bounds().size.width, view.bounds().size.height);
        let tabs = NSSegmentedControl::new(d.mtm());
        let names = ["Модели", "Промпты", "Языки", "Система", "Профиль"];
        tabs.setSegmentCount(names.len() as isize);
        tabs.setTrackingMode(NSSegmentSwitchTracking::SelectOne);
        tabs.setSegmentDistribution(NSSegmentDistribution::FillEqually);
        tabs.setSelectedSegment(0);
        bind(&tabs, d, Action::Page);
        put(
            &view,
            &tabs,
            (w - 582.) / 2.,
            15.,
            582.,
            31.,
            TOP | RIGHT | Mask::ViewMaxXMargin,
        );
        let mut pages = Vec::new();
        let mut rows = Vec::new();
        for (i, name) in names.iter().enumerate() {
            tabs.setLabel_forSegment(&ns(name), i as isize);
            let page = NSView::new(d.mtm());
            put(&view, &page, 22., 65., w - 44., h - 141., FILL);
            page.setHidden(i != 0);
            if i < 3 {
                rows.push(Row::new(d, &page, name));
            }
            pages.push(page);
        }
        let model = ModelEditor::new(d, &pages[0], s);
        let p = &pages[1];
        let pw = p.bounds().size.width;
        let ph = p.bounds().size.height;
        caption(p, "Название", 2., 48., 150., TOP);
        let prompt_name = field(p, "Название промпта", 0., 67., pw, TOP | WIDTH);
        caption(p, "Инструкция для модели", 2., 107., 300., TOP);
        let prompt_text = editor(p, "Текст промпта", rect(0., 127., pw, ph - 176.), true);
        hint(
            p,
            "{language} заменяется языком перевода. Форматирование и переносы строк сохраняются.",
            2.,
            ph - 36.,
            pw - 4.,
            33.,
            BOTTOM | WIDTH,
        );
        let l = &pages[2];
        caption(l, "Название языка", 2., 48., 200., TOP);
        let language = field(l, "Название языка", 0., 67., pw, TOP | WIDTH);
        hint(l,"Это название попадёт в инструкцию для модели. Стрелки меняют порядок языков в главном окне.",2.,110.,pw-4.,50.,TOP|WIDTH);
        let system = System::new(&pages[3], s);
        let p = &pages[4];
        heading(p, "Перенос настроек", 2., 5., 320.);
        hint(p,"В JSON сохраняются модели, адреса API, промпты, языки и оформление. Значения API-ключей из .env не экспортируются. Поддерживается settings.json прежней версии.",2.,34.,pw-4.,54.,TOP|WIDTH);
        let import = button(d, "Импортировать…", Action::Import);
        let export = button(d, "Экспортировать…", Action::Export);
        put(p, &import, 0., 92., 163., 31., TOP);
        put(p, &export, 166., 92., 167., 31., TOP);
        import.setEnabled(!c.demo);
        export.setEnabled(!c.demo);
        for (name, path, y) in [
            ("Профиль", &c.config.settings_path, 159.),
            ("Файл ключей", &c.config.env_path, 238.),
        ] {
            heading(p, name, 2., y, 225.);
            let value = if c.demo {
                "В демо файлы не используются.".to_string()
            } else {
                path.display().to_string()
            };
            let path_label = hint(p, &value, 2., y + 23., pw - 4., 50., TOP | WIDTH);
            path_label.setSelectable(true);
            path_label.setToolTip(Some(&ns(&value)));
        }
        let about = button(d, "О программе…", Action::About);
        put(p, &about, 0., 330., 149., 31., TOP);
        caption(
            p,
            &format!("Translator Rust {VERSION} · AppKit"),
            163.,
            338.,
            315.,
            TOP,
        );
        let save = button(d, "Сохранить", Action::SavePrefs);
        let cancel = button(d, "Отменить", Action::CancelPrefs);
        save.setKeyEquivalent(&ns("s"));
        save.setKeyEquivalentModifierMask(NSEventModifierFlags::Command);
        save.setToolTip(Some(&ns("Сохранить все изменения (⌘S)")));
        put(&view, &save, w - 143., h - 54., 126., 32., BOTTOM | RIGHT);
        put(&view, &cancel, w - 262., h - 54., 116., 32., BOTTOM | RIGHT);
        let feedback = hint(&view, "", 24., h - 61., w - 302., 56., BOTTOM | WIDTH);
        let mut this = Self {
            window,
            original: s.clone(),
            draft: Draft::new(s),
            tabs,
            pages,
            rows,
            model,
            prompt_name,
            prompt_text,
            language,
            system,
            feedback,
        };
        for k in Kind::ALL {
            this.populate(k, c);
        }
        this.note("Изменения применятся после сохранения.");
        this
    }
    fn populate(&mut self, k: Kind, c: &Controller) {
        self.rows[k.index()].refresh(&self.draft, k);
        match k {
            Kind::Models => self.model.update(c, &self.draft),
            Kind::Prompts => {
                let p = self.draft.prompt();
                self.prompt_name.setStringValue(&ns(&p.name));
                self.prompt_text.setString(&ns(&p.text));
                self.prompt_text.setSelectedRange(NSRange::new(0, 0));
                self.prompt_text.scrollRangeToVisible(NSRange::new(0, 0));
                if let Some(u) = self.prompt_text.undoManager() {
                    u.removeAllActions();
                }
            }
            Kind::Languages => self.language.setStringValue(&ns(&self.draft.language())),
        }
    }
    fn page(&self, index: usize) {
        self.window.makeFirstResponder(None);
        self.tabs.setSelectedSegment(index as isize);
        for (i, p) in self.pages.iter().enumerate() {
            p.setHidden(i != index);
        }
        self.window.recalculateKeyViewLoop();
        self.note("");
    }
    pub fn loaded(&mut self, id: u64, result: Result<Vec<ModelInfo>, String>) {
        self.model.loaded(id, result);
    }
    pub fn error(&self, msg: &str) {
        update_status(&self.feedback, msg, true);
    }
    fn note(&self, msg: &str) {
        update_status(&self.feedback, msg, false);
    }
    fn prompt_value(&self) -> Prompt {
        Prompt {
            name: self.prompt_name.stringValue().to_string(),
            text: self.prompt_text.string().to_string(),
        }
    }
    fn row_dirty(&self, k: Kind) -> bool {
        match k {
            Kind::Models => {
                !self.model.token.stringValue().is_empty()
                    || self.model.fields() != self.draft.model_fields()
            }
            Kind::Prompts => self.prompt_value() != self.draft.prompt(),
            Kind::Languages => self.language.stringValue().to_string() != self.draft.language(),
        }
    }
    fn dirty(&self) -> bool {
        let mut edited = self.draft.settings.clone();
        self.system.read(&mut edited);
        edited != self.original
            || !self.draft.keys.is_empty()
            || Kind::ALL.iter().any(|&k| self.row_dirty(k))
    }
    pub fn may_close(&self) -> bool {
        !self.dirty()
            || confirm(
                self.window.mtm(),
                "Закрыть без сохранения?",
                "Все изменения в настройках будут отменены.",
                "Не сохранять",
            )
    }
    fn collect(&mut self, k: Kind, c: &Controller) -> Result<(), String> {
        if !self.row_dirty(k) {
            return Ok(());
        }
        match k {
            Kind::Models => {
                let data = self.model.fields();
                let token = self.model.token.stringValue().to_string();
                data.validate(&token, false)?;
                let variable = data.link.access_token_env.trim();
                if !token.is_empty() && !self.draft.secret(&c.config,variable).is_empty() && !confirm(
                    self.window.mtm(),"Заменить сохранённый ключ?",
                    &format!("Новое значение {variable} будет использоваться всеми моделями с этой переменной."),"Заменить"){
                    return Err("Ключ не заменён. Чтобы оставить прежний, очистите поле нового ключа.".into())
                }
                self.draft.set_model(data, &token)?;
                self.model.token.setStringValue(&ns(""));
            }
            Kind::Prompts => self.draft.set_prompt(self.prompt_value())?,
            Kind::Languages => self
                .draft
                .set_language(&self.language.stringValue().to_string())?,
        }
        self.rows[k.index()].refresh(&self.draft, k);
        Ok(())
    }
    fn row_action(&mut self, k: Kind, a: Action, c: &mut Controller) -> Result<(), String> {
        let selected = pick(&self.rows[k.index()].menu);
        if a == Action::Remove {
            if self.draft.active(k).is_some()
                && !confirm(
                    self.window.mtm(),
                    "Удалить выбранную запись?",
                    "Список изменится после сохранения настроек. Сохранённые ключи не удаляются.",
                    "Удалить",
                )
            {
                return Ok(());
            }
            self.draft.remove(k)?;
        } else {
            if let Err(e) = self.collect(k, c) {
                self.rows[k.index()].refresh(&self.draft, k);
                return Err(e);
            }
            match a {
                Action::Row => self.draft.select(k, Some(selected)),
                Action::Add => self.draft.select(k, None),
                Action::Up => self.draft.reorder(k, -1),
                Action::Down => self.draft.reorder(k, 1),
                _ => {}
            }
        }
        if k == Kind::Models {
            c.cancel_catalog();
        }
        self.populate(k, c);
        if a == Action::Add {
            let f: &NSTextField = match k {
                Kind::Models => &self.model.id,
                Kind::Prompts => &self.prompt_name,
                Kind::Languages => &self.language,
            };
            self.window.makeFirstResponder(Some(f));
        }
        self.note("Изменения пока не сохранены.");
        Ok(())
    }
    fn save(&mut self, c: &mut Controller, desktop: Option<&mut Desktop>) -> Result<(), String> {
        self.window.makeFirstResponder(None);
        for k in Kind::ALL {
            if let Err(e) = self.collect(k, c) {
                self.page(k.index());
                return Err(e);
            }
        }
        let mut settings = self.draft.settings.clone();
        self.system.read(&mut settings);
        if settings.languages.available.is_empty() {
            self.page(2);
            return Err("Добавьте хотя бы один язык.".into());
        }
        settings.settings_window = geometry(&self.window);
        settings.window = c.config.settings.window.clone();
        if settings.hotkey != c.config.settings.hotkey {
            if let Err(e) =
                desktop::validate_shortcut(&settings.hotkey.modifiers, &settings.hotkey.key)
            {
                self.page(3);
                return Err(e);
            }
        }
        let key = settings.hotkey.clone();
        with_hotkey(c, desktop, &key, |c| c.save(settings, &self.draft.keys))?;
        Ok(())
    }
    #[allow(deprecated)] // setAllowedFileTypes also works on macOS 11 without optional UTType linkage.
    fn file(&self, import: bool) -> Option<PathBuf> {
        let m = self.window.mtm();
        let files = NSArray::from_retained_slice(&[ns("json")]);
        let url = if import {
            let p = NSOpenPanel::openPanel(m);
            p.setTitle(Some(&ns("Импортировать настройки")));
            p.setCanChooseDirectories(false);
            p.setCanChooseFiles(true);
            p.setAllowsMultipleSelection(false);
            p.setAllowedFileTypes(Some(&files));
            p.setAllowsOtherFileTypes(false);
            if p.runModal() != 1 {
                return None;
            }
            p.URL()
        } else {
            let p = NSSavePanel::savePanel(m);
            p.setTitle(Some(&ns("Экспортировать настройки")));
            p.setNameFieldStringValue(&ns("translator-settings.json"));
            p.setAllowedFileTypes(Some(&files));
            p.setAllowsOtherFileTypes(false);
            p.setCanCreateDirectories(true);
            if p.runModal() != 1 {
                return None;
            }
            p.URL()
        }?;
        Some(PathBuf::from(url.path()?.to_string()))
    }

    pub fn action(
        &mut self,
        a: Action,
        c: &mut Controller,
        desktop: Option<&mut Desktop>,
    ) -> Result<bool, String> {
        let tab = self.tabs.selectedSegment().max(0) as usize;
        match a {
            Action::Page => self.page(tab),
            Action::Row | Action::Add | Action::Remove | Action::Up | Action::Down => {
                self.window.makeFirstResponder(None);
                if let Some(k) = Kind::from_page(tab) {
                    self.row_action(k, a, c)?;
                }
            }
            Action::Provider => self.model.change_provider(c, &self.draft),
            Action::Catalog => {
                self.note("");
                self.model.fetch(c, &self.draft)?;
            }
            Action::CancelCatalog => {
                c.cancel_catalog();
                self.model.reset_catalog();
            }
            Action::FindCatalog => self.model.filter(),
            Action::CatalogPick => self.model.select_catalog(),
            Action::SavePrefs => {
                self.save(c, desktop)?;
                return Ok(true);
            }
            Action::Import | Action::Export => {
                if self.dirty() {
                    return Err("Сначала сохраните изменения или отмените их.".into());
                }
                let Some(path) = self.file(a == Action::Import) else {
                    return Ok(false);
                };
                if !path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
                {
                    return Err("Выберите файл JSON.".into());
                }
                if a == Action::Import {
                    let mut parsed = c.config.clone();
                    parsed.import(&path)?;
                    if !confirm(self.window.mtm(),"Заменить текущие настройки?",
                        "Действующие модели, подключения и промпты заменятся настройками из файла. Ключи останутся в .env.","Импортировать"){return Ok(false)}
                    with_hotkey(c, desktop, &parsed.settings.hotkey, |s| s.import(&path))?;
                    return Ok(true);
                }
                c.export(&path)?;
                self.note("Профиль экспортирован без ключей из .env.");
            }
            _ => {}
        }
        Ok(false)
    }
}

fn with_hotkey(
    c: &mut Controller,
    desktop: Option<&mut Desktop>,
    next: &Hotkey,
    write: impl FnOnce(&mut Controller) -> Result<(), String>,
) -> Result<(), String> {
    let old = c.config.settings.hotkey.clone();
    let Some(d) = desktop.filter(|_| &old != next) else {
        return write(c);
    };
    desktop::validate_shortcut(&next.modifiers, &next.key)?;
    d.set_hotkey(&next.modifiers, &next.key)?;
    if let Err(e) = write(c) {
        if let Err(restore) = d.set_hotkey(&old.modifiers, &old.key) {
            return Err(format!("{e} Не удалось вернуть сочетание: {restore}"));
        }
        return Err(e);
    }
    Ok(())
}

impl Preferences {
    pub fn test_pages(&self) -> Result<(), String> {
        if !self.window.isVisible()
            || self.tabs.segmentCount() != 5
            || !self.model.token.stringValue().is_empty()
            || self.dirty()
        {
            return Err("Preference initial state does not match demo".into());
        }
        for i in 0..self.pages.len() {
            self.page(i);
            if self.tabs.selectedSegment() != i as isize
                || self
                    .pages
                    .iter()
                    .enumerate()
                    .any(|(n, p)| p.isHidden() == (n == i))
            {
                return Err(format!("Incorrect preferences page {i}"));
            }
        }
        self.page(0);
        Ok(())
    }
}
