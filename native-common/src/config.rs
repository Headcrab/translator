//! Portable, typed equivalent of settings_manager.py and env_utils.py.
//! Tokens never belong to Settings, which is the only serializable application state.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashSet},
    env, fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        OnceLock,
    },
};

const BUNDLED: &str = include_str!("../data/settings.json");
const SETTINGS_VAR: &str = "LLM_TRANSLATOR_SETTINGS_FILE";
const MAX_FILE_SIZE: u64 = 8 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    pub window: Geometry,
    pub settings_window: Geometry,
    pub providers: BTreeMap<String, Provider>,
    pub languages: Languages,
    pub models: Models,
    pub prompts: Prompts,
    pub hotkey: Hotkey,
    pub behavior: Behavior,
    pub theme: Theme,
    pub font: Font,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub system_prompt: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Geometry {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Provider {
    pub access_token_env: String,
    pub api_endpoint: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub folder_id: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelKey {
    pub provider: String,
    pub model_name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Model {
    pub provider: String,
    pub model_name: String,
    #[serde(default)]
    pub streaming: bool,
}

impl Model {
    pub fn key(&self) -> ModelKey {
        ModelKey {
            provider: self.provider.clone(),
            model_name: self.model_name.clone(),
        }
    }

    fn matches(&self, key: &ModelKey) -> bool {
        self.provider == key.provider && self.model_name == key.model_name
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prompt {
    pub name: String,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Models {
    pub available: Vec<Model>,
    pub current: Option<ModelKey>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prompts {
    pub available: Vec<Prompt>,
    pub current: Option<Prompt>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Languages {
    pub available: Vec<String>,
    pub current: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hotkey {
    pub modifiers: Vec<String>,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Behavior {
    pub start_minimized: bool,
    pub minimize_to_tray_on_close: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Theme {
    pub mode: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Font {
    pub family: String,
    pub size: i32,
}

// Parse once. The embedded starter catalog retains the original 30 models, 11 prompts
// and eight languages. Unlike a copied personal profile it starts visible and neutral.
fn catalog() -> &'static Settings {
    static CATALOG: OnceLock<Settings> = OnceLock::new();
    CATALOG.get_or_init(|| serde_json::from_str(BUNDLED).expect("invalid bundled settings.json"))
}

impl Default for Settings {
    fn default() -> Self {
        catalog().clone()
    }
}

macro_rules! catalog_default {
    ($type:ty, $field:ident) => {
        impl Default for $type {
            fn default() -> Self {
                catalog().$field.clone()
            }
        }
    };
}

catalog_default!(Geometry, window);
catalog_default!(Hotkey, hotkey);
catalog_default!(Behavior, behavior);
catalog_default!(Theme, theme);
catalog_default!(Font, font);

fn legacy_defaults() -> Settings {
    // A partial *existing* file inherits Python's defaults, not the starter catalog.
    Settings {
    window: Geometry {
        x: 100,
        y: 100,
        width: 800,
        height: 600,
    },
    settings_window: Geometry {
        x: 150,
        y: 150,
        width: 800,
        height: 600,
    },
    languages: Languages {
        available: ["Русский", "English", "Deutsch", "Français", "Español"]
            .into_iter()
            .map(String::from)
            .collect(),
        current: "English".into(),
    },
    models: Models::default(),
    prompts: Prompts {
        available: [
            ("Базовый", "Переведи следующий текст на указанный язык, сохраняя стиль и тон оригинала."),
            ("Формальный", "Переведи следующий текст на указанный язык, используя формальный стиль и деловой тон."),
            ("Разговорный", "Переведи следующий текст на указанный язык, используя разговорный стиль и неформальный тон."),
        ].into_iter().map(|(name, text)| Prompt { name: name.into(), text: text.into() }).collect(),
        current: None,
    },
    ..Default::default()
    }
}

fn overlay(target: &mut Value, supplied: Value) {
    match (target, supplied) {
        (Value::Object(base), Value::Object(fields)) => {
            for (name, value) in fields {
                overlay(base.entry(name).or_insert(Value::Null), value);
            }
        }
        (target, value) => *target = value,
    }
}

fn migrate_selection(group: &mut Value, model: bool) {
    let Some(obj) = group.as_object_mut() else {
        return;
    };
    let Some(current) = obj.get("current") else {
        return;
    };
    let catalog = obj.get("available").and_then(Value::as_array);
    let choice = match current {
        Value::String(label) => catalog.and_then(|items| {
            items.iter().find(|item| {
                item.get("name") == Some(current)
                    || (model
                        && (item.get("model_name") == Some(current)
                            || matches!((item["model_name"].as_str(), item["provider"].as_str()),
                        (Some(name), Some(provider)) if label == &format!("{name} - {provider}"))))
            })
        }),
        Value::Object(_) if model => {
            if current["provider"].is_string() && current["model_name"].is_string() {
                return;
            }
            None
        }
        Value::Object(_) => catalog.and_then(|items| {
            items
                .iter()
                .find(|item| item["name"].is_string() && item["name"] == current["name"])
        }),
        _ => None,
    };
    let resolved = choice.cloned().unwrap_or(Value::Null);
    obj.insert("current".into(), resolved);
}

impl Settings {
    pub fn from_json(input: &str) -> Result<Self, String> {
        let supplied: Value =
            serde_json::from_str(input.trim_start_matches('\u{feff}')).map_err(|err| {
                format!(
                    "Некорректный JSON настроек: строка {}, столбец {}.",
                    err.line(),
                    err.column()
                )
            })?;
        let obj = supplied
            .as_object()
            .ok_or("В настройках ожидался объект JSON.")?;
        let mut raw =
            serde_json::to_value(legacy_defaults()).map_err(|_| "Нет базовых настроек.")?;
        if !obj.is_empty()
            && !obj
                .keys()
                .any(|key| raw.get(key).is_some() || key == "system_prompt")
        {
            return Err("В файле нет разделов LLM Translator.".into());
        }
        overlay(&mut raw, supplied);
        migrate_selection(&mut raw["models"], true);
        migrate_selection(&mut raw["prompts"], false);
        if let Some(providers) = raw["providers"].as_object_mut() {
            for provider in providers.values_mut().filter_map(Value::as_object_mut) {
                for key in ["api_endpoint", "access_token_env", "folder_id"] {
                    if provider.get(key).is_some_and(Value::is_null) {
                        provider.insert(key.into(), Value::String(String::new()));
                    }
                }
            }
        }
        if let Some(font) = raw["font"].as_object_mut() {
            if let Some(size) = font.get("size").and_then(Value::as_str) {
                font.insert(
                    "size".into(),
                    Value::from(size.trim().parse::<i32>().unwrap_or(12)),
                );
            }
        }
        // Do not display serde's offending value: it could be a key pasted by mistake.
        let mut settings: Self = serde_json::from_value(raw)
            .map_err(|_| "Проверьте структуру настроек: неверное поле или тип значения.")?;
        settings.normalize();
        settings.validate()?;
        Ok(settings)
    }

    pub fn normalize(&mut self) {
        for (name, base) in &catalog().providers {
            let provider = self
                .providers
                .entry(name.clone())
                .or_insert_with(|| base.clone());
            let mut endpoint = provider
                .api_endpoint
                .trim()
                .trim_end_matches('/')
                .to_string();
            if endpoint.is_empty() {
                endpoint.clone_from(&base.api_endpoint);
            } else if name == "OpenAI" {
                if let Some(root) = endpoint.strip_suffix("/chat/completions") {
                    endpoint = root.to_owned();
                }
            } else if !matches!(name.as_str(), "Anthropic" | "Google" | "Yandex")
                && endpoint.ends_with("/v1")
            {
                endpoint.push_str("/chat/completions");
            }
            provider.api_endpoint = endpoint;
            provider.access_token_env = provider.access_token_env.trim().to_owned();
            provider.folder_id = provider.folder_id.trim().to_owned();
        }
        let mut seen = HashSet::new();
        self.models
            .available
            .retain(|model| seen.insert((model.provider.clone(), model.model_name.clone())));
        if let Some(key) = &self.models.current {
            if !self.models.available.iter().any(|model| model.matches(key)) {
                self.models.current = None;
            }
        }
        self.prompts.current = self
            .prompts
            .current
            .as_ref()
            .and_then(|selected| {
                self.prompts
                    .available
                    .iter()
                    .find(|p| p.name == selected.name)
            })
            .cloned();
        if !self.languages.available.contains(&self.languages.current) {
            self.languages.current = self
                .languages
                .available
                .first()
                .cloned()
                .unwrap_or_default();
        }
        if !matches!(self.theme.mode.as_str(), "light" | "dark" | "system") {
            self.theme.mode = "system".to_owned();
        }
        if !(1..=200).contains(&self.font.size) {
            self.font.size = 12;
        }
        for window in [&mut self.window, &mut self.settings_window] {
            if !(1..=32768).contains(&window.width) {
                window.width = 800;
            }
            if !(1..=32768).contains(&window.height) {
                window.height = 600;
            }
        }
    }

    pub fn current_model(&self) -> Option<&Model> {
        self.models
            .current
            .as_ref()
            .and_then(|key| {
                self.models
                    .available
                    .iter()
                    .find(|model| model.matches(key))
            })
            .or_else(|| self.models.available.first())
    }

    pub fn current_prompt(&self) -> Option<&Prompt> {
        self.prompts
            .current
            .as_ref()
            .and_then(|selected| {
                self.prompts
                    .available
                    .iter()
                    .find(|p| p.name == selected.name)
            })
            .or_else(|| self.prompts.available.first())
    }

    pub fn uses_custom_connection(&self, name: &str) -> bool {
        match (self.providers.get(name), catalog().providers.get(name)) {
            (Some(active), Some(base)) => {
                active.access_token_env != base.access_token_env
                    || active.api_endpoint.trim_end_matches('/')
                        != base.api_endpoint.trim_end_matches('/')
            }
            _ => true,
        }
    }

    fn validate(&self) -> Result<(), String> {
        for provider in self.providers.values() {
            if !provider.access_token_env.is_empty() && !valid_env_key(&provider.access_token_env) {
                return Err("Укажите имя переменной окружения, а не сам API-ключ.".into());
            }
            let endpoint = provider.api_endpoint.as_str();
            let authority = endpoint
                .split_once("://")
                .map_or(endpoint, |(_, tail)| tail)
                .split(['/', '?', '#'])
                .next()
                .unwrap_or("");
            let sensitive_query = endpoint.split_once('?').is_some_and(|(_, query)| {
                query.split('&').any(|field| {
                    let key = field.split('=').next().unwrap_or("").to_ascii_lowercase();
                    matches!(
                        key.as_str(),
                        "key"
                            | "token"
                            | "api_key"
                            | "api-key"
                            | "apikey"
                            | "access_token"
                            | "authorization"
                            | "password"
                            | "secret"
                            | "auth"
                    )
                })
            });
            if authority.contains('@') || sensitive_query {
                return Err(
                    "Не добавляйте ключ или пароль в адрес API. Используйте переменную окружения."
                        .into(),
                );
            }
        }
        if self
            .models
            .available
            .iter()
            .any(|m| m.provider.trim().is_empty() || m.model_name.trim().is_empty())
        {
            return Err("У модели должны быть указаны провайдер и название.".into());
        }
        Ok(())
    }

    fn json_bytes(&self) -> Result<Vec<u8>, String> {
        self.validate()?;
        let mut data =
            serde_json::to_vec_pretty(self).map_err(|_| "Не удалось собрать JSON настроек.")?;
        data.push(b'\n');
        Ok(data)
    }
}

pub fn valid_env_key(key: &str) -> bool {
    let mut bytes = key.bytes();
    bytes
        .next()
        .is_some_and(|ch| ch.is_ascii_alphabetic() || ch == b'_')
        && bytes.all(|ch| ch.is_ascii_alphanumeric() || ch == b'_')
}

fn assignment(line: &str) -> Option<(&str, &str, bool)> {
    let line = line.trim_start_matches('\u{feff}').trim();
    let exported = line.starts_with("export ") || line.starts_with("export\t");
    let line = if exported {
        line[6..].trim_start()
    } else {
        line
    };
    let (key, value) = line.split_once('=')?;
    let key = key.trim();
    valid_env_key(key).then_some((key, value.trim(), exported))
}

fn parse_value(text: &str) -> String {
    // Preserve Unicode; only double-quoted values interpret backslash escapes.
    if let Some(quote @ ('\'' | '"')) = text.chars().next() {
        let mut value = String::new();
        let mut escaped = false;
        for (i, ch) in text.char_indices().skip(1) {
            if escaped {
                match ch {
                    'n' => value.push('\n'),
                    'r' => value.push('\r'),
                    't' => value.push('\t'),
                    '\\' | '"' | '\'' => value.push(ch),
                    _ => {
                        value.push('\\');
                        value.push(ch);
                    }
                }
                escaped = false;
            } else if quote == '"' && ch == '\\' {
                escaped = true;
            } else if ch == quote {
                let rest = text[i + 1..].trim_start();
                if rest.is_empty() || rest.starts_with('#') {
                    return value;
                }
                break;
            } else {
                value.push(ch);
            }
        }
    }
    text.split_once(" #")
        .map_or(text, |(v, _)| v)
        .trim()
        .to_string()
}

fn format_value(value: &str) -> String {
    if value.is_empty() {
        "\"\"".to_string()
    } else if value
        .chars()
        .any(|c| c.is_whitespace() || matches!(c, '#' | '"' | '\''))
    {
        if value.contains('\'') {
            format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
        } else {
            format!("'{value}'")
        }
    } else {
        value.to_string()
    }
}

fn updated_env(existing: &str, values: &BTreeMap<String, String>) -> Result<String, String> {
    for (key, value) in values {
        if !valid_env_key(key) {
            return Err("Некорректное имя переменной окружения.".into());
        }
        if value.contains(['\r', '\n', '\0']) {
            return Err("Значение переменной окружения должно быть одной строкой.".into());
        }
    }
    let newline = if existing.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut out = String::with_capacity(existing.len());
    let mut seen = HashSet::new();
    let existing = if let Some(body) = existing.strip_prefix('\u{feff}') {
        out.push('\u{feff}');
        body
    } else {
        existing
    };
    for line in existing.split_inclusive('\n') {
        if let Some((key, _, export)) = assignment(line) {
            if let Some(value) = values.get(key) {
                if seen.insert(key) {
                    if export {
                        out.push_str("export ");
                    }
                    out.push_str(&format!("{key}={}{newline}", format_value(value)));
                }
                continue;
            }
        }
        out.push_str(line);
    }
    for (key, value) in values {
        if !seen.contains(key.as_str()) {
            if !out.is_empty() && !out.ends_with(['\n', '\u{feff}']) {
                out.push_str(newline);
            }
            out.push_str(&format!("{key}={}{newline}", format_value(value)));
        }
    }
    Ok(out)
}

fn read_text(path: &Path) -> Result<String, String> {
    if !path.is_file() {
        return Err("Ожидался обычный файл.".into());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|file| file.take(MAX_FILE_SIZE + 1).read_to_end(&mut bytes))
        .map_err(|err| format!("Не удалось прочитать файл: {err}."))?;
    if bytes.len() as u64 > MAX_FILE_SIZE {
        return Err("Конфигурация превышает 8 МБ.".into());
    }
    String::from_utf8(bytes).map_err(|_| "Сохраните файл в кодировке UTF-8.".into())
}

// Same-directory rename: a failed write cannot leave a partially truncated config.
// New directories and files are private from creation, not chmod'ed after writing.
fn write_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if bytes.len() as u64 > MAX_FILE_SIZE {
        return Err("Конфигурация превышает 8 МБ.".into());
    }
    if path.as_os_str().is_empty() {
        return Err("Открыт временный профиль без пути сохранения.".into());
    }
    let parent = path.parent().unwrap_or(Path::new("."));
    let parent = if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    };
    let attempt = || -> io::Result<()> {
        let mut dirs = fs::DirBuilder::new();
        dirs.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            dirs.mode(0o700);
        }
        dirs.create(parent)?;
        match fs::symlink_metadata(path) {
            Ok(info) if !info.is_file() || info.permissions().readonly() => {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "Файл защищён от записи, является ссылкой или каталогом",
                ));
            }
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        static NONCE: AtomicUsize = AtomicUsize::new(0);
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        for _ in 0..32 {
            let tmp = parent.join(format!(
                ".llm-{}-{}.tmp",
                std::process::id(),
                NONCE.fetch_add(1, Ordering::Relaxed)
            ));
            let mut writer = match options.open(&tmp) {
                Ok(file) => file,
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(err) => return Err(err),
            };
            let written = writer.write_all(bytes).and_then(|_| writer.sync_all());
            drop(writer);
            let result = written.and_then(|_| fs::rename(&tmp, path));
            if result.is_err() {
                let _ = fs::remove_file(&tmp);
            }
            return result;
        }
        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "Не удалось создать временный файл",
        ))
    };
    attempt().map_err(|err| format!("Не удалось сохранить файл: {err}."))
}

fn config_dirs() -> Result<(PathBuf, PathBuf), String> {
    #[cfg(windows)]
    {
        let base = env::var_os("APPDATA")
            .or_else(|| env::var_os("USERPROFILE"))
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .ok_or("Не найден каталог AppData.")?;
        Ok((base.join("LLMTranslatorRust"), base.join("LLMTranslator")))
    }
    #[cfg(not(windows))]
    {
        let home = env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .ok_or("Не удалось определить домашнюю папку.")?;
        #[cfg(target_os = "macos")]
        {
            let base = home.join("Library/Application Support");
            Ok((base.join("LLMTranslatorRust"), base.join("LLMTranslator")))
        }
        #[cfg(not(target_os = "macos"))]
        {
            let legacy_base = home.join(".config");
            let base = env::var_os("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .unwrap_or_else(|| legacy_base.clone());
            Ok((
                base.join("llm_translator_rust"),
                legacy_base.join("llm_translator"),
            ))
        }
    }
}

#[derive(Clone, Default)]
pub struct Config {
    pub settings: Settings,
    pub settings_path: PathBuf,
    pub env_path: PathBuf,
    pub imported_from: Option<PathBuf>,
    // Never derive Debug or Serialize for Config. Do not mutate global process
    // variables from a GUI thread; overrides persist for this session only.
    file_env: std::sync::Arc<BTreeMap<String, String>>,
    session_env: BTreeMap<String, String>,
}

impl Config {
    /// Isolated review mode: no discovery, process credentials or implicit writes.
    pub fn temporary_demo() -> Result<Self, String> {
        Ok(Self::default())
    }

    /// Open a distinct, persistent profile if a normal settings or .env file is
    /// unreadable. Never truncate the suspect file and never import its neighbors.
    pub fn recovery() -> Result<Self, String> {
        let (base, _) = config_dirs()?;
        Self::recovery_in(&base)
    }

    fn recovery_in(base: &Path) -> Result<Self, String> {
        let dir = base.join("Recovery");
        Self::from_dirs(
            Some(dir.join("settings.recovered.json")),
            &dir,
            &[],
            &dir,
            &dir,
        )
    }

    pub fn load() -> Result<Self, String> {
        let cwd = env::current_dir().map_err(|_| "Не удалось определить текущий каталог.")?;
        let executable =
            env::current_exe().map_err(|_| "Не удалось определить путь приложения.")?;
        let mut local = vec![executable.parent().unwrap_or(&cwd).to_path_buf()];
        // On macOS, also support .env and settings.json beside the .app bundle.
        if let Some(dir) = executable
            .ancestors()
            .find(|p| p.extension().is_some_and(|ext| ext == "app"))
            .and_then(Path::parent)
        {
            local.push(dir.to_path_buf());
        }
        let explicit = env::var_os(SETTINGS_VAR)
            .filter(|value| !value.is_empty())
            .map(|path| cwd.join(path));
        let (rust_dir, legacy_dir) = match config_dirs() {
            Ok(dirs) => dirs,
            Err(_) if explicit.is_some() => (cwd.clone(), cwd.clone()),
            Err(error) => return Err(error),
        };
        Self::from_dirs(explicit, &cwd, &local, &rust_dir, &legacy_dir)
    }

    fn from_dirs(
        explicit: Option<PathBuf>,
        cwd: &Path,
        local: &[PathBuf],
        rust_dir: &Path,
        legacy_dir: &Path,
    ) -> Result<Self, String> {
        let path = explicit
            .clone()
            .unwrap_or_else(|| rust_dir.join("settings.json"));
        if path.file_name().is_some_and(|name| name == ".env") {
            return Err("Для настроек выберите JSON, не .env.".into());
        }
        let imported_from =
            if explicit.is_none() && !path.try_exists().map_err(|e| e.to_string())? {
                local
                    .iter()
                    .map(PathBuf::as_path)
                    .chain([cwd, legacy_dir])
                    .map(|dir| dir.join("settings.json"))
                    .find(|candidate| candidate.is_file())
            } else {
                None
            };
        let source = imported_from.as_deref().unwrap_or(&path);
        let settings = if source.try_exists().map_err(|e| e.to_string())? {
            Settings::from_json(&read_text(source)?)?
        } else {
            Settings::default()
        };

        let profile_dir = path.parent().unwrap_or(rust_dir);
        let mut env_files = Vec::new();
        for dir in std::iter::once(cwd)
            .chain(local.iter().map(PathBuf::as_path))
            .chain([profile_dir])
            .chain(explicit.is_none().then_some(legacy_dir))
        {
            let candidate = dir.join(".env");
            if candidate.is_file() && !env_files.contains(&candidate) {
                env_files.push(candidate);
            }
        }
        let env_path = env_files
            .first()
            .cloned()
            .unwrap_or_else(|| profile_dir.join(".env"));
        let mut file_env = BTreeMap::new();
        for file in env_files {
            let body = read_text(&file)?;
            for line in body.lines() {
                if let Some((name, value, _)) = assignment(line) {
                    file_env
                        .entry(name.to_owned())
                        .or_insert_with(|| parse_value(value));
                }
            }
        }
        Ok(Self {
            settings,
            settings_path: path,
            env_path,
            imported_from,
            file_env: file_env.into(),
            session_env: BTreeMap::new(),
        })
    }

    pub fn env_value(&self, key: &str) -> String {
        if self.settings_path.as_os_str().is_empty() || !valid_env_key(key) {
            return String::new();
        }
        self.session_env
            .get(key)
            .cloned()
            .or_else(|| env::var(key).ok())
            .or_else(|| self.file_env.get(key).cloned())
            .unwrap_or_default()
    }

    pub fn token(&self, provider: &str) -> String {
        self.settings
            .providers
            .get(provider)
            .map(|provider| self.env_value(&provider.access_token_env))
            .unwrap_or_default()
    }

    pub fn save(&mut self) -> Result<(), String> {
        let mut candidate = self.settings.clone();
        candidate.normalize();
        write_private(&self.settings_path, &candidate.json_bytes()?)?;
        self.settings = candidate;
        Ok(())
    }

    /// Apply the two files as a single GUI action. A missing or invalid .env is
    /// never silently replaced; a failed credential write restores the profile.
    pub fn save_with_envs(&mut self, values: &BTreeMap<String, String>) -> Result<(), String> {
        if values.is_empty() {
            return self.save();
        }
        // Validate both payloads before touching disk; re-read .env on commit
        // so editing one provider does not drop unrelated external edits.
        updated_env("", values)?;
        if self.settings_path.as_os_str().is_empty() || self.env_path.as_os_str().is_empty() {
            return Err("Временный профиль не сохраняется.".into());
        }
        let previous = if self.settings_path.try_exists().map_err(|e| e.to_string())? {
            Some(read_text(&self.settings_path)?)
        } else {
            None
        };
        let mut candidate = self.settings.clone();
        candidate.normalize();
        write_private(&self.settings_path, &candidate.json_bytes()?)?;
        if let Err(error) = self.set_envs(values) {
            let rollback = match previous {
                Some(text) => write_private(&self.settings_path, text.as_bytes()),
                None => fs::remove_file(&self.settings_path).map_err(|e| e.to_string()),
            };
            return match rollback {
                Ok(()) => Err(error),
                Err(_) => Err(format!(
                    "{error} Не удалось восстановить предыдущий JSON. Проверьте настройки."
                )),
            };
        }
        self.settings = candidate;
        Ok(())
    }

    #[cfg(test)]
    pub fn set_env(&mut self, key: &str, value: &str) -> Result<(), String> {
        self.set_envs(&BTreeMap::from([(key.trim().to_owned(), value.to_owned())]))
    }

    pub fn set_envs(&mut self, values: &BTreeMap<String, String>) -> Result<(), String> {
        if values.is_empty() {
            return Ok(());
        }
        let existing = if self.env_path.try_exists().map_err(|e| e.to_string())? {
            read_text(&self.env_path)?
        } else {
            String::new()
        };
        let body = updated_env(&existing, values)?;
        write_private(&self.env_path, body.as_bytes())?;
        self.session_env.extend(values.clone());
        Ok(())
    }

    /// Stage a profile without reading secrets from the imported directory.
    /// The caller must explicitly save to commit it to the Rust profile.
    pub fn import(&mut self, path: &Path) -> Result<(), String> {
        self.settings = Settings::from_json(&read_text(path)?)?;
        self.imported_from = Some(path.to_path_buf());
        Ok(())
    }

    pub fn export(&self, path: &Path) -> Result<(), String> {
        if path.file_name().is_some_and(|name| name == ".env") || path == self.env_path {
            return Err("Файл .env предназначен только для ключей.".into());
        }
        if self.imported_from.as_deref().is_some_and(|source| {
            source == path
                || matches!((source.canonicalize(), path.canonicalize()), (Ok(a), Ok(b)) if a == b)
        }) {
            return Err("Выберите новый файл: исходные настройки остаются без изменений.".into());
        }
        write_private(path, &self.settings.json_bytes()?)
    }
}

#[cfg(test)]
mod tests;
