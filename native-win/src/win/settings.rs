//! A Win32 owned settings window. Edits remain in a draft until Save. Keys are
//! staged apart from the serializable profile and never read into edit boxes.
use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

static CATALOG_ID: AtomicU64 = AtomicU64::new(1);
const TABS: &[&str] = &["Модели", "Промпты", "Языки", "Приложение", "Профиль"];
const THEMES: &[&str] = &["system", "light", "dark"];

#[derive(PartialEq)]
pub(super) enum PanelResult {
    Stay,
    Closed,
    Saved,
}

pub(super) struct Panel {
    pub w: Window,
    draft: Settings,
    keys: BTreeMap<String, String>,
    page: usize,
    row: Option<usize>,
    initial: Option<Form>,
    providers: Vec<String>,
    hotkey_names: Vec<String>,
    displayed_hotkey: Hotkey,
    models: Vec<llm::ModelInfo>,
    pending: Option<u64>,
    imported: Option<PathBuf>,
}

fn controls(w: &mut Window) {
    w.add(
        NAV,
        "SysTabControl32",
        "",
        WS_TABSTOP | TCS_SINGLELINE | TCS_FOCUSONBUTTONDOWN,
        0,
    );
    for (i, title) in TABS.iter().enumerate() {
        let mut t = wide(title);
        let item = TCITEMW {
            mask: TCIF_TEXT,
            pszText: t.as_mut_ptr(),
            ..Default::default()
        };
        send(
            w.at(NAV),
            TCM_INSERTITEMW,
            i,
            (&item as *const TCITEMW) as isize,
        );
    }
    w.edit(FILTER, 0);
    cue(w.at(FILTER), "Поиск по списку");
    w.list(ITEMS);
    w.button(REVERT_ENTRY, "Отменить правку");
    w.button(ADD, "Добавить");
    w.button(REMOVE, "Удалить");
    w.button(UP, "Вверх");
    w.button(DOWN, "Вниз");
    w.label(PROVIDER_LABEL, "Провайдер");
    w.dropdown(PROVIDER);
    w.checkbox(STREAM, "Потоковый ответ");
    w.label(MODEL_LABEL, "ID модели");
    w.edit(MODEL_ID, 0);
    w.label(URL_LABEL, "Адрес API");
    w.edit(URL, 0);
    w.label(ENV_LABEL, "Переменная");
    w.edit(ENV, 0);
    w.label(KEY_LABEL, "API-ключ");
    w.edit(TOKEN, ES_PASSWORD as u32);
    w.label(FOLDER_LABEL, "Folder ID");
    w.edit(FOLDER, 0);
    w.button(REFRESH, "Загрузить модели");
    w.edit(SEARCH, 0);
    cue(w.at(SEARCH), "Поиск в каталоге");
    w.list(CATALOG);
    w.label(NAME_LABEL, "Название");
    w.edit(ENTRY_NAME, 0);
    w.label(
        PROMPT_BODY_LABEL,
        "Текст промпта  ·  {language} подставит язык перевода",
    );
    w.edit(BODY, (ES_MULTILINE | ES_WANTRETURN) as u32);
    w.label(TITLE_UI, "Оформление");
    w.label(THEME_LABEL, "Тема окна");
    w.dropdown(THEME);
    w.label(FONT_LABEL, "Шрифт текста");
    w.label(FONT, "");
    w.button(CHOOSE_FONT, "Выбрать шрифт…");
    w.label(TITLE_CAPTURE, "Захват выделенного текста");
    for (id, name) in [(CTRL, "Ctrl"), (ALT, "Alt"), (SHIFT, "Shift"), (WIN, "Win")] {
        w.checkbox(id, name)
    }
    w.dropdown(KEY);
    w.label(HINT_CAPTURE,"Сочетание вставляет выделенный текст, но не отправляет его в сеть. Для отправки нажмите Ctrl+Enter.");
    w.checkbox(SMALL, "Запускать свёрнутым");
    w.checkbox(TRAY, "При закрытии скрывать в области уведомлений");
    w.label(TITLE_FILE, "Текущий профиль");
    w.edit(PATH, (ES_MULTILINE | ES_READONLY) as u32);
    w.label(HINT_FILE,"Файл JSON содержит настройки, но не API-ключи. При импорте файл .env из соседней папки не читается. Изменения вступят в силу только после сохранения.");
    w.button(IMPORT, "Импорт JSON…");
    w.button(EXPORT, "Экспорт JSON…");
    w.label(NOTICE, "");
    w.add(
        SAVE,
        "BUTTON",
        "Сохранить",
        WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
        0,
    );
    w.button(REVERT, "Отмена");
}

impl Panel {
    pub fn new(owner: HWND, c: &Controller, edit: bool) -> Result<Self, String> {
        let draft = c.config.settings.clone();
        let mut w = Window::new(
            owner,
            "Настройки • Translator Rust",
            &draft.settings_window,
            null_mut(),
        )?;
        controls(&mut w);
        w.complete()?;
        let mut panel = Self {
            w,
            draft,
            keys: BTreeMap::new(),
            page: 0,
            row: None,
            initial: None,
            providers: vec![],
            hotkey_names: vec![],
            displayed_hotkey: Hotkey::default(),
            models: vec![],
            pending: None,
            imported: None,
        };
        panel.setup(c);
        panel.retheme();
        panel.open_page(0, c);
        if edit {
            panel
                .w
                .put(NOTICE, "Измените параметры и нажмите «Сохранить».");
        }
        Ok(panel)
    }
    pub fn first_focus(&self, edit: bool) -> HWND {
        self.w.at(if edit { MODEL_ID } else { ITEMS })
    }
    pub fn retheme(&mut self) {
        self.w
            .theme(&self.draft, &[TITLE_UI, TITLE_CAPTURE, TITLE_FILE], &[]);
        self.layout();
    }
    fn setup(&mut self, c: &Controller) {
        self.providers = PROVIDERS.iter().map(|s| s.to_string()).collect();
        for p in self
            .draft
            .providers
            .keys()
            .chain(self.draft.models.available.iter().map(|m| &m.provider))
        {
            if !self.providers.contains(p) {
                self.providers.push(p.clone());
            }
        }
        let w = &self.w;
        combo(
            w.at(PROVIDER),
            &self
                .providers
                .iter()
                .cloned()
                .enumerate()
                .collect::<Vec<_>>(),
            None,
        );
        options(
            w.at(THEME),
            &["Системная", "Светлая", "Тёмная"],
            THEMES.iter().position(|v| *v == self.draft.theme.mode),
        );
        self.font_label();
        for (id, aliases) in [
            (CTRL, &["ctrl", "control"][..]),
            (ALT, &["alt", "option"]),
            (SHIFT, &["shift"]),
            (WIN, &["win", "windows", "super", "meta", "cmd", "command"]),
        ] {
            w.flag(
                id,
                self.draft
                    .hotkey
                    .modifiers
                    .iter()
                    .any(|m| aliases.contains(&m.to_ascii_lowercase().as_str())),
            );
        }
        self.hotkey_names = std::iter::once(String::new())
            .chain(('A'..='Z').chain('0'..='9').map(|ch| ch.to_string()))
            .chain((1..=12).map(|n| format!("F{n}")))
            .chain(
                [
                    "Esc",
                    "Tab",
                    "Space",
                    "Enter",
                    "Backspace",
                    "Insert",
                    "Delete",
                    "Home",
                    "End",
                    "PageUp",
                    "PageDown",
                    "Left",
                    "Right",
                    "Up",
                    "Down",
                ]
                .into_iter()
                .map(String::from),
            )
            .collect();
        let key = &self.draft.hotkey.key;
        let selected = self
            .hotkey_names
            .iter()
            .position(|s| s.eq_ignore_ascii_case(key))
            .unwrap_or_else(|| {
                self.hotkey_names.push(key.clone());
                self.hotkey_names.len() - 1
            });
        let mut key_labels = self.hotkey_names.clone();
        key_labels[0] = "Отключено".into();
        combo(
            w.at(KEY),
            &key_labels.into_iter().enumerate().collect::<Vec<_>>(),
            Some(selected),
        );
        self.displayed_hotkey = self.read_hotkey();
        w.flag(SMALL, self.draft.behavior.start_minimized);
        w.flag(TRAY, self.draft.behavior.minimize_to_tray_on_close);
        w.put(
            PATH,
            &if c.demo {
                "Временный демонстрационный профиль".to_string()
            } else {
                c.config.settings_path.display().to_string()
            },
        );
        w.enabled(IMPORT, !c.demo);
        w.enabled(EXPORT, !c.demo);
    }
    fn read_hotkey(&self) -> Hotkey {
        let key = self
            .w
            .select(KEY)
            .and_then(|i| self.hotkey_names.get(i))
            .cloned()
            .unwrap_or_default();
        Hotkey {
            modifiers: [(CTRL, "ctrl"), (ALT, "alt"), (SHIFT, "shift"), (WIN, "win")]
                .into_iter()
                .filter(|(id, _)| self.w.on(*id))
                .map(|(_, s)| s.to_string())
                .collect(),
            key,
        }
    }
    fn sync_system(&mut self) {
        let key = self.read_hotkey();
        if key != self.displayed_hotkey {
            self.draft.hotkey = key.clone();
            self.displayed_hotkey = key;
        }
        self.draft.behavior.start_minimized = self.w.on(SMALL);
        self.draft.behavior.minimize_to_tray_on_close = self.w.on(TRAY);
        self.draft.theme.mode = self
            .w
            .select(THEME)
            .and_then(|i| THEMES.get(i))
            .unwrap_or(&"system")
            .to_string();
    }
    fn font_label(&self) {
        self.w.put(
            FONT,
            &format!("{}, {} пт", self.draft.font.family, self.draft.font.size),
        );
    }
    fn section(&self) -> Option<List> {
        [List::Models, List::Prompts, List::Languages]
            .get(self.page)
            .copied()
    }
    fn provider(&self) -> String {
        self.w
            .select(PROVIDER)
            .and_then(|i| self.providers.get(i))
            .cloned()
            .unwrap_or_default()
    }
    fn yandex(&self) -> bool {
        self.provider().eq_ignore_ascii_case("yandex")
    }
    fn open_page(&mut self, page: usize, c: &Controller) {
        self.page = page;
        self.w.visible(REVERT_ENTRY, page < 3);
        send(self.w.at(NAV), TCM_SETCURSEL, page, 0);
        for (ids, visible) in [
            (FILTER..=DOWN, page < 3),
            (PROVIDER_LABEL..=CATALOG, page == 0),
            (NAME_LABEL..=ENTRY_NAME, page == 1 || page == 2),
            (PROMPT_BODY_LABEL..=BODY, page == 1),
            (TITLE_UI..=TRAY, page == 3),
            (TITLE_FILE..=EXPORT, page == 4),
        ] {
            for id in ids {
                self.w.visible(id, visible);
            }
        }
        self.w.put(FILTER, "");
        self.initial = None;
        self.row = None;
        if let Some(list) = self.section() {
            self.load_row(list.selected(&self.draft), c);
        } else {
            self.w.put(
                NOTICE,
                if page == 4 {
                    "Экспорт не включает API-ключи."
                } else {
                    "Ctrl+S — сохранить изменения."
                },
            );
        }
        self.layout();
    }
    fn load_row(&mut self, index: Option<usize>, c: &Controller) {
        let Some(list) = self.section() else { return };
        self.row = index;
        let value = Form::new(list, &self.draft, index);
        let w = &self.w;
        let mut notice = if index.is_some() {
            "Сохранение сделает выбранную запись активной."
        } else {
            "Заполните данные новой записи."
        };
        match &value {
            Form::Model(f) => {
                let row = self
                    .providers
                    .iter()
                    .position(|p| p == &f.item.provider)
                    .unwrap_or(0);
                send(w.at(PROVIDER), CB_SETCURSEL, row, 0);
                w.flag(STREAM, f.item.streaming);
                w.put(MODEL_ID, &f.item.model_name);
                self.load_connection(c, &f.connection);
                notice = "Адрес и ключ общие для всех моделей провайдера.";
            }
            Form::Prompt(p) => {
                w.put(ENTRY_NAME, &p.name);
                w.put(BODY, &p.text);
            }
            Form::Language(s) => w.put(ENTRY_NAME, s),
        }
        w.put(NOTICE, notice);
        self.initial = Some(value);
        self.models.clear();
        self.pending = None;
        self.clear_results();
        self.rebuild_list();
        self.layout();
    }
    fn load_connection(&self, c: &Controller, provider: &Provider) {
        let w = &self.w;
        w.put(URL, &provider.api_endpoint);
        w.put(ENV, &provider.access_token_env);
        w.put(FOLDER, &provider.folder_id);
        w.put(TOKEN, "");
        self.token_hint(c);
    }
    fn value(&self, c: &Controller, key: &str) -> String {
        self.keys
            .get(key)
            .cloned()
            .unwrap_or_else(|| c.config.env_value(key))
    }
    fn token_hint(&self, c: &Controller) {
        let key = self.w.txt(ENV);
        cue(
            self.w.at(TOKEN),
            if self.value(c, key.trim()).is_empty() {
                "Ключ не задан"
            } else {
                "Ключ уже задан. Оставьте пустым, чтобы сохранить."
            },
        );
    }
    fn clear_results(&self) {
        self.w.put(SEARCH, "");
        self.w.put(REFRESH, "Загрузить модели");
        listbox(self.w.at(CATALOG), &[], None);
    }
    fn invalidate(&mut self, c: &mut Controller) {
        if self.pending.take().is_some() {
            c.cancel_catalog();
        }
        self.models.clear();
        self.clear_results();
    }
    fn rebuild_list(&self) {
        if let Some(list) = self.section() {
            let filter = self.w.txt(FILTER);
            let rows = list.rows(&self.draft, &filter);
            listbox(self.w.at(ITEMS), &rows, self.row);
            let shown = self.row.is_some_and(|i| rows.iter().any(|(n, _)| *n == i));
            self.w.enabled(REMOVE, shown);
            self.w.enabled(
                UP,
                shown && filter.is_empty() && self.row.is_some_and(|i| i > 0),
            );
            self.w.enabled(
                DOWN,
                shown
                    && filter.is_empty()
                    && self.row.is_some_and(|i| i + 1 < list.len(&self.draft)),
            );
        }
    }
    fn model_form(&self) -> ModelForm {
        let w = &self.w;
        ModelForm {
            item: Model {
                provider: self.provider(),
                model_name: w.txt(MODEL_ID),
                streaming: w.on(STREAM),
            },
            connection: Provider {
                api_endpoint: w.txt(URL),
                access_token_env: w.txt(ENV),
                folder_id: w.txt(FOLDER),
            },
            token: w.txt(TOKEN),
        }
    }
    fn current(&self) -> Option<Form> {
        Some(match self.section()? {
            List::Models => Form::Model(self.model_form()),
            List::Languages => Form::Language(self.w.txt(ENTRY_NAME)),
            List::Prompts => Form::Prompt(Prompt {
                name: self.w.txt(ENTRY_NAME),
                text: self.w.txt(BODY),
            }),
        })
    }
    fn apply_entry(&mut self, c: &Controller) -> Result<(), String> {
        let Some(next) = self.current() else {
            return Ok(());
        };
        if self.initial.as_ref() == Some(&next) {
            return Ok(());
        }
        if let Form::Model(m) = &next {
            let key = m.connection.access_token_env.trim();
            if !m.token.is_empty()
                && !self.value(c, key).is_empty()
                && !confirm(
                    self.w.h,
                    "Для этой переменной ключ уже задан. Заменить его при сохранении?",
                )
            {
                return Err(
                    "Замена отменена. Очистите поле API-ключа, чтобы оставить прежний.".into(),
                );
            }
        }
        let i = next.apply(&mut self.draft, self.row, &mut self.keys)?;
        self.row = Some(i);
        self.initial = Some(Form::new(self.section().unwrap(), &self.draft, self.row));
        if self.page == 0 {
            self.w.put(TOKEN, "");
            self.token_hint(c);
        }
        self.rebuild_list();
        Ok(())
    }
    fn save(&mut self, c: &mut Controller, d: &mut Option<Desktop>) -> Result<(), String> {
        self.apply_entry(c)?;
        self.sync_system();
        if self.draft.languages.available.is_empty() {
            return Err("Добавьте язык перевода.".into());
        }
        self.draft.normalize();
        self.draft.window = c.config.settings.window.clone();
        if let Some(g) = self.w.geometry() {
            self.draft.settings_window = g;
        }
        let key = &self.draft.hotkey;
        let prev = c.config.settings.hotkey.clone();
        let changed = key != &prev;
        if changed {
            desktop::validate_shortcut(&key.modifiers, &key.key)?;
            if let Some(d) = d.as_mut() {
                d.set_hotkey(&key.modifiers, &key.key)?
            }
        }
        if let Err(e) = c.save(self.draft.clone(), &self.keys) {
            if changed {
                if let Some(d) = d.as_mut() {
                    if let Err(r) = d.set_hotkey(&prev.modifiers, &prev.key) {
                        return Err(format!("{e}\nНе удалось вернуть прежнее сочетание: {r}"));
                    }
                }
            }
            return Err(e);
        }
        if self.imported.is_some() {
            c.config.imported_from = self.imported.clone();
        }
        Ok(())
    }
    fn switch_row(&mut self, c: &mut Controller, index: Option<usize>) -> Result<(), String> {
        let Some(list) = self.section() else {
            return Ok(());
        };
        if let Err(e) = self.apply_entry(c) {
            self.rebuild_list();
            return Err(e);
        }
        if let Some(i) = index {
            if i >= list.len(&self.draft) {
                return Ok(());
            }
            list.select(&mut self.draft, i);
        }
        self.invalidate(c);
        self.load_row(index, c);
        if index.is_none() {
            focus(
                self.w
                    .at(if self.page == 0 { MODEL_ID } else { ENTRY_NAME }),
            );
        }
        Ok(())
    }
    fn dirty(&mut self, c: &Controller) -> bool {
        self.sync_system();
        self.draft != c.config.settings || !self.keys.is_empty() || self.current() != self.initial
    }
    fn profile(&mut self, c: &mut Controller, save: bool) -> Result<(), String> {
        if c.demo {
            return Err("Импорт и экспорт недоступны в демо.".into());
        }
        self.sync_system();
        let Some(path) = file(self.w.h, save)? else {
            return Ok(());
        };
        let mut isolated = c.config.clone();
        if save {
            if path
                .file_name()
                .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(".env"))
                || path
                    .to_string_lossy()
                    .eq_ignore_ascii_case(&isolated.settings_path.to_string_lossy())
            {
                return Err("Выберите отдельный JSON-файл для экспорта.".into());
            }
            isolated.settings = self.draft.clone();
            if self.imported.is_some() {
                isolated.imported_from = self.imported.clone();
            }
            isolated.export(&path)?;
            self.w
                .put(NOTICE, "Настройки экспортированы без API-ключей.");
        } else {
            isolated.import(&path)?;
            if !confirm(self.w.h,"Загрузить настройки из JSON вместо текущего черновика? API-ключи не импортируются. Чтобы применить изменения, нажмите «Сохранить»."){return Ok(())}
            self.draft = isolated.settings;
            self.keys.clear();
            self.imported = Some(path);
            self.setup(c);
            self.retheme();
            self.w.put(
                NOTICE,
                "Профиль загружен. Для применения нажмите «Сохранить».",
            );
        }
        Ok(())
    }
    fn catalog(&mut self, c: &mut Controller) -> Result<(), String> {
        if self.pending.is_some() {
            self.invalidate(c);
            self.w.put(NOTICE, "Загрузка моделей отменена.");
            return Ok(());
        }
        if c.demo {
            return Err("Каталог отключён в автономном демо.".into());
        }
        let form = self.model_form();
        let m = form.catalog(|key| self.value(c, key))?;
        let custom_key = !m.access_token.is_empty()
            && c.config
                .settings
                .providers
                .get(&m.provider)
                .is_none_or(|p| p.access_token_env != form.connection.access_token_env.trim());
        if !consent(self.w.h, c, &m, true, custom_key) {
            self.w.put(NOTICE, "Загрузка отменена.");
            return Ok(());
        }
        let id = CATALOG_ID.fetch_add(1, Ordering::Relaxed);
        c.list_models(id, m)?;
        self.models.clear();
        self.clear_results();
        self.pending = Some(id);
        self.w.put(REFRESH, "Остановить");
        self.w.put(NOTICE, "Запрашиваю список моделей…");
        Ok(())
    }
    pub fn on_models(&mut self, id: u64, models: Result<Vec<llm::ModelInfo>, String>) {
        if self.pending != Some(id) || self.page != 0 {
            return;
        }
        self.pending = None;
        self.w.put(REFRESH, "Загрузить модели");
        match models {
            Ok(rows) => {
                self.models = rows;
                self.filter_models();
                self.w.put(
                    NOTICE,
                    &format!(
                        "В каталоге: {}. Выберите модель для подстановки ID.",
                        self.models.len()
                    ),
                );
            }
            Err(e) => {
                self.w.put(NOTICE, "Не удалось загрузить список моделей.");
                error(self.w.h, &e);
            }
        }
    }
    fn filter_models(&self) {
        let q = self.w.txt(SEARCH).trim().to_lowercase();
        let rows = self
            .models
            .iter()
            .enumerate()
            .filter_map(|(i, m)| {
                if !q.is_empty()
                    && ![&m.model_name, &m.name, &m.description]
                        .iter()
                        .any(|s| s.to_lowercase().contains(&q))
                {
                    return None;
                }
                Some((
                    i,
                    if m.name.is_empty() || m.model_name == m.name {
                        m.model_name.clone()
                    } else {
                        format!("{}  ·  {}", m.model_name, m.name)
                    },
                ))
            })
            .collect::<Vec<_>>();
        listbox(self.w.at(CATALOG), &rows, None);
    }
    pub fn command(
        &mut self,
        id: usize,
        n: u32,
        c: &mut Controller,
        d: &mut Option<Desktop>,
    ) -> Result<PanelResult, String> {
        let w = &self.w;
        match id {
            REVERT | CLOSE => {
                if !self.dirty(c)
                    || confirm(self.w.h, "Закрыть настройки без сохранения изменений?")
                {
                    return Ok(PanelResult::Closed);
                }
            }
            SAVE => {
                self.save(c, d)?;
                return Ok(PanelResult::Saved);
            }
            NAV => {
                let target = send(w.at(NAV), TCM_GETCURSEL, 0, 0) as usize;
                if target < TABS.len() && target != self.page {
                    if let Err(e) = self.apply_entry(c) {
                        send(self.w.at(NAV), TCM_SETCURSEL, self.page, 0);
                        return Err(e);
                    }
                    self.invalidate(c);
                    self.sync_system();
                    self.open_page(target, c);
                }
            }
            ITEMS if n == LBN_SELCHANGE || n == LBN_DBLCLK => {
                if let Some(i) = selected(w.at(ITEMS), false) {
                    if self.row != Some(i) {
                        self.switch_row(c, Some(i))?;
                    }
                    if n == LBN_DBLCLK {
                        focus(
                            self.w
                                .at(if self.page == 0 { MODEL_ID } else { ENTRY_NAME }),
                        );
                    }
                }
            }
            FILTER if n == EN_CHANGE => self.rebuild_list(),
            ADD => {
                w.put(FILTER, "");
                self.switch_row(c, None)?;
            }
            REVERT_ENTRY => {
                if let Some(list) = self.section() {
                    self.invalidate(c);
                    self.w.put(FILTER, "");
                    self.load_row(list.selected(&self.draft), c);
                }
            }
            REMOVE => {
                if let (Some(list), Some(i)) = (self.section(), self.row) {
                    if selected(w.at(ITEMS), false) == Some(i)
                        && confirm(
                            w.h,
                            &format!("Удалить «{}» из списка?", list.title(&self.draft, i)),
                        )
                    {
                        list.remove(&mut self.draft, i)?;
                        self.invalidate(c);
                        self.w.put(FILTER, "");
                        self.load_row(list.selected(&self.draft), c);
                    }
                }
            }
            UP | DOWN => {
                if let (Some(list), Some(i)) = (self.section(), self.row) {
                    if !self.w.txt(FILTER).is_empty() {
                        return Ok(PanelResult::Stay);
                    }
                    self.apply_entry(c)?;
                    if let Some(next) =
                        list.shift(&mut self.draft, i, if id == UP { -1 } else { 1 })
                    {
                        self.invalidate(c);
                        self.load_row(Some(next), c);
                    }
                }
            }
            PROVIDER if n == CBN_SELCHANGE && self.page == 0 => {
                let next = self.provider();
                if self
                    .initial
                    .as_ref()
                    .is_some_and(|f| matches!(f,Form::Model(m) if m.item.provider==next))
                    && self.w.txt(ENV) == connection(&self.draft, &next).access_token_env
                {
                    return Ok(PanelResult::Stay);
                }
                self.invalidate(c);
                self.load_connection(c, &connection(&self.draft, &next));
                self.w.put(MODEL_ID, "");
                self.layout();
                self.w
                    .put(NOTICE, "Укажите ID модели или загрузите её из каталога.");
            }
            URL | ENV | TOKEN | FOLDER if n == EN_CHANGE && self.page == 0 => {
                if id == ENV {
                    self.token_hint(c);
                }
                if self.pending.is_some() || !self.models.is_empty() {
                    self.invalidate(c);
                }
            }
            REFRESH if self.page == 0 => self.catalog(c)?,
            SEARCH if n == EN_CHANGE => self.filter_models(),
            CATALOG if n == LBN_SELCHANGE || n == LBN_DBLCLK => {
                if let Some(m) = selected(w.at(CATALOG), false).and_then(|i| self.models.get(i)) {
                    w.put(MODEL_ID, &m.model_name);
                    w.put(
                        NOTICE,
                        if m.description.trim().is_empty() {
                            "ID модели подставлен."
                        } else {
                            &m.description
                        },
                    );
                }
            }
            THEME if n == CBN_SELCHANGE => {
                self.sync_system();
                self.retheme();
            }
            CHOOSE_FONT => {
                if let Some(font) = font_dialog(w.h, &self.draft.font) {
                    self.draft.font = font;
                    self.font_label();
                }
            }
            IMPORT | EXPORT => self.profile(c, id == EXPORT)?,
            _ => {}
        }
        Ok(PanelResult::Stay)
    }
    pub fn layout(&self) {
        layout_settings(&self.w, self.page, self.page == 0 && self.yandex());
    }
}
