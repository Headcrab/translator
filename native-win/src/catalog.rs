//! State shared by native listboxes and dropdowns. Indexes are stored in item data;
//! filtering never turns a display row into an index in a different collection.
use std::collections::BTreeMap;
use translator_native::{
    config::{self, Model, Prompt, Provider, Settings},
    llm,
};

pub const PROVIDERS: &[&str] = &[
    "OpenAI",
    "Anthropic",
    "Google",
    "OpenRouter",
    "Groq",
    "DeepSeek",
    "Mistral",
    "xAI",
    "Together",
    "Perplexity",
    "Yandex",
    "Cerebras",
    "Nebius",
    "Custom",
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum List {
    Models,
    Prompts,
    Languages,
}
impl List {
    pub fn len(self, s: &Settings) -> usize {
        match self {
            Self::Languages => s.languages.available.len(),
            Self::Models => s.models.available.len(),
            Self::Prompts => s.prompts.available.len(),
        }
    }
    pub fn title(self, s: &Settings, i: usize) -> String {
        match self {
            Self::Models => {
                let m = &s.models.available[i];
                format!("{}  ·  {}", m.model_name, m.provider)
            }
            Self::Languages => s.languages.available[i].clone(),
            Self::Prompts => s.prompts.available[i].name.clone(),
        }
    }
    pub fn selected(self, s: &Settings) -> Option<usize> {
        match self {
            Self::Models => {
                let active = s.current_model()?;
                s.models.available.iter().position(|m| m == active)
            }
            Self::Prompts => {
                let active = s.current_prompt()?;
                s.prompts.available.iter().position(|p| p == active)
            }
            Self::Languages => s
                .languages
                .available
                .iter()
                .position(|n| n == &s.languages.current),
        }
    }
    pub fn select(self, s: &mut Settings, i: usize) {
        match self {
            Self::Models => s.models.current = s.models.available.get(i).map(Model::key),
            Self::Prompts => s.prompts.current = s.prompts.available.get(i).cloned(),
            Self::Languages => {
                s.languages.current = s.languages.available.get(i).cloned().unwrap_or_default()
            }
        }
    }
    pub fn rows(self, s: &Settings, filter: &str) -> Vec<(usize, String)> {
        let f = filter.to_lowercase();
        (0..self.len(s))
            .map(|i| (i, self.title(s, i)))
            .filter(|(_, name)| name.to_lowercase().contains(f.trim()))
            .collect()
    }
    pub fn remove(self, s: &mut Settings, i: usize) -> Result<(), String> {
        if i >= self.len(s) {
            return Err("Выберите запись.".into());
        }
        if self == Self::Languages && self.len(s) == 1 {
            return Err("Нужен хотя бы один язык перевода.".into());
        }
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
        Ok(())
    }
    pub fn shift(self, s: &mut Settings, i: usize, step: isize) -> Option<usize> {
        let j = i.checked_add_signed(step)?;
        if i >= self.len(s) || j >= self.len(s) {
            return None;
        }
        match self {
            Self::Models => s.models.available.swap(i, j),
            Self::Prompts => s.prompts.available.swap(i, j),
            Self::Languages => s.languages.available.swap(i, j),
        }
        self.select(s, j);
        Some(j)
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct ModelForm {
    pub item: Model,
    pub connection: Provider,
    // Entered privately; never prefill the edit control with a token from disk.
    pub token: String,
}
#[derive(Clone, PartialEq, Eq)]
pub enum Form {
    Model(ModelForm),
    Prompt(Prompt),
    Language(String),
}

pub fn connection(s: &Settings, provider: &str) -> Provider {
    s.providers
        .get(provider)
        .cloned()
        .unwrap_or_else(|| Provider {
            access_token_env: format!("{}_API_KEY", provider.to_ascii_uppercase()),
            ..Default::default()
        })
}
impl Form {
    pub fn new(list: List, s: &Settings, i: Option<usize>) -> Self {
        match list {
            List::Models => {
                let item = i
                    .and_then(|i| s.models.available.get(i))
                    .cloned()
                    .unwrap_or_else(|| Model {
                        provider: s
                            .current_model()
                            .map_or("OpenAI", |m| m.provider.as_str())
                            .to_string(),
                        streaming: true,
                        ..Default::default()
                    });
                Self::Model(ModelForm {
                    connection: connection(s, &item.provider),
                    item,
                    token: String::new(),
                })
            }
            List::Languages => Self::Language(
                i.and_then(|i| s.languages.available.get(i))
                    .cloned()
                    .unwrap_or_default(),
            ),
            List::Prompts => Self::Prompt(
                i.and_then(|i| s.prompts.available.get(i))
                    .cloned()
                    .unwrap_or_default(),
            ),
        }
    }
    pub fn apply(
        self,
        s: &mut Settings,
        i: Option<usize>,
        keys: &mut BTreeMap<String, String>,
    ) -> Result<usize, String> {
        let list = match self {
            Self::Language(_) => List::Languages,
            Self::Model(_) => List::Models,
            Self::Prompt(_) => List::Prompts,
        };
        if i.is_some_and(|n| n >= list.len(s)) {
            return Err("Выберите текущую запись.".into());
        }
        let index = i.unwrap_or_else(|| list.len(s));
        fn put<T>(list: &mut Vec<T>, i: usize, item: T) {
            if i == list.len() {
                list.push(item)
            } else {
                list[i] = item
            }
        }
        match self {
            Self::Model(mut f) => {
                f.validate(false)?;
                f.item.model_name = f.item.model_name.trim().to_string();
                if s.models.available.iter().enumerate().any(|(n, m)| {
                    n != index
                        && m.provider.eq_ignore_ascii_case(&f.item.provider)
                        && m.model_name == f.item.model_name
                }) {
                    return Err("Такая модель у этого провайдера уже добавлена.".into());
                }
                f.connection.api_endpoint = f.connection.api_endpoint.trim().into();
                f.connection.access_token_env = f.connection.access_token_env.trim().into();
                f.connection.folder_id = f.connection.folder_id.trim().into();
                if !f.token.is_empty() {
                    keys.insert(
                        f.connection.access_token_env.clone(),
                        f.token.trim().to_string(),
                    );
                }
                s.providers.insert(f.item.provider.clone(), f.connection);
                put(&mut s.models.available, index, f.item);
            }
            Self::Prompt(mut p) => {
                p.name = p.name.trim().into();
                if p.name.is_empty() || p.text.trim().is_empty() {
                    return Err("Укажите название и текст промпта.".into());
                }
                if s.prompts
                    .available
                    .iter()
                    .enumerate()
                    .any(|(n, m)| n != index && m.name.to_lowercase() == p.name.to_lowercase())
                {
                    return Err("Промпт с таким названием уже есть.".into());
                }
                put(&mut s.prompts.available, index, p);
            }
            Self::Language(name) => {
                let name = name.trim();
                if name.is_empty() {
                    return Err("Укажите название языка.".into());
                }
                if s.languages
                    .available
                    .iter()
                    .enumerate()
                    .any(|(n, m)| n != index && m.to_lowercase() == name.to_lowercase())
                {
                    return Err("Язык уже добавлен.".into());
                }
                put(&mut s.languages.available, index, name.to_string());
            }
        }
        list.select(s, index);
        Ok(index)
    }
}

impl ModelForm {
    fn local(&self) -> bool {
        self.item.provider.eq_ignore_ascii_case("custom")
            && llm::is_loopback(self.connection.api_endpoint.trim())
    }
    fn yandex(&self) -> bool {
        self.item.provider.eq_ignore_ascii_case("yandex")
    }
    fn validate(&self, catalog: bool) -> Result<(), String> {
        let key = self.connection.access_token_env.trim();
        let endpoint = self.connection.api_endpoint.trim();
        if self.item.provider.is_empty() {
            return Err("Выберите провайдера.".into());
        }
        if !catalog && self.item.model_name.trim().is_empty() {
            return Err("Введите ID модели или выберите её в каталоге.".into());
        }
        if !(config::valid_env_key(key) || self.local() && key.is_empty() && self.token.is_empty())
        {
            return Err("Укажите имя переменной для API-ключа, например OPENAI_API_KEY.".into());
        }
        if self.token.contains(['\r', '\n', '\0'])
            || (!self.token.is_empty() && self.token.trim().is_empty())
        {
            return Err("Некорректный API-ключ.".into());
        }
        if !endpoint.is_empty() || self.item.provider.eq_ignore_ascii_case("Custom") {
            llm::validate_endpoint(endpoint)?
        }
        if self.yandex() && !catalog && self.connection.folder_id.trim().is_empty() {
            return Err("Укажите Folder ID для Yandex Cloud.".into());
        }
        Ok(())
    }
    pub fn catalog(&self, token: impl FnOnce(&str) -> String) -> Result<llm::Model, String> {
        self.validate(true)?;
        let access_token = if self.yandex() {
            String::new()
        } else if !self.token.is_empty() {
            self.token.trim().to_string()
        } else {
            token(self.connection.access_token_env.trim())
        };
        if access_token.is_empty() && !self.local() && !self.yandex() {
            return Err(
                "Нужен API-ключ для загрузки каталога. ID модели можно ввести вручную.".into(),
            );
        }
        Ok(llm::Model {
            provider: self.item.provider.clone(),
            model_name: self.item.model_name.trim().to_string(),
            streaming: self.item.streaming,
            api_endpoint: self.connection.api_endpoint.trim().into(),
            access_token,
            folder_id: self.connection.folder_id.trim().into(),
        })
    }
}
pub fn as_windows(s: &str) -> String {
    s.replace("\r\n", "\n")
        .replace('\n', "\r\n")
        .replace('\0', "�")
}
pub fn as_plain(s: &str) -> String {
    s.replace("\r\n", "\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn focused_filtered_rows_have_correct_target() {
        let mut s = Settings::default();
        let all = List::Models.rows(&s, "");
        let rows = List::Models.rows(&s, "anthrOPic");
        assert!(!rows.is_empty() && rows.len() < all.len());
        let i = rows[0].0;
        List::Models.select(&mut s, i);
        assert_eq!(s.current_model().unwrap().provider, "Anthropic");
        assert_eq!(List::Models.selected(&s), Some(i));
    }
    #[test]
    fn collection_crud_reorder_and_duplicate_protection() {
        let mut s = Settings::default();
        let mut env = BTreeMap::new();
        let lang = List::Languages;
        let added = Form::Language("  Тест ".into())
            .apply(&mut s, None, &mut env)
            .unwrap();
        assert_eq!(s.languages.current, "Тест");
        let baseline = s.clone();
        assert!(Form::Language("тЕСт".into())
            .apply(&mut s, None, &mut env)
            .is_err());
        assert_eq!(s, baseline);
        assert_eq!(lang.shift(&mut s, added, -1), Some(added - 1));
        assert_eq!(s.languages.current, "Тест");
        lang.remove(&mut s, added - 1).unwrap();
        assert!(!s.languages.available.contains(&"Тест".to_string()));
        let f = Form::Prompt(Prompt {
            name: "P".into(),
            text: "Hello\n{language}".into(),
        });
        let i = f.apply(&mut s, None, &mut env).unwrap();
        assert_eq!(s.current_prompt().unwrap().text, "Hello\n{language}");
        List::Prompts.remove(&mut s, i).unwrap();
        for section in [List::Languages, List::Models, List::Prompts] {
            let i = section.selected(&s).unwrap();
            let f = Form::new(section, &s, Some(i));
            let title = section.title(&s, i);
            assert_eq!(i, f.apply(&mut s, Some(i), &mut env).unwrap());
            assert_eq!(section.title(&s, i), title);
        }
    }
    #[test]
    fn model_edit_is_atomic_and_creds_separate() {
        let mut s = Settings::default();
        let mut env = BTreeMap::new();
        let mut f = ModelForm {
            item: Model {
                provider: "Custom".into(),
                model_name: "local-test".into(),
                streaming: true,
            },
            connection: Provider {
                api_endpoint: "http://127.0.0.1:9010/v1".into(),
                ..Default::default()
            },
            token: String::new(),
        };
        assert!(f.catalog(|_| String::new()).is_ok());
        let i = Form::Model(f.clone())
            .apply(&mut s, None, &mut env)
            .unwrap();
        assert!(env.is_empty());
        f.token = "dummy-token".into();
        assert!(Form::Model(f.clone())
            .apply(&mut s, Some(i), &mut env)
            .is_err());
        f.connection.access_token_env = "TEST_TOKEN".into();
        let baseline = s.clone();
        assert!(Form::Model(f.clone())
            .apply(&mut s, None, &mut env)
            .is_err());
        assert!(env.is_empty());
        assert_eq!(baseline, s);
        Form::Model(f.clone())
            .apply(&mut s, Some(i), &mut env)
            .unwrap();
        assert_eq!(env.get("TEST_TOKEN").unwrap(), "dummy-token");
        assert!(!format!("{s:?}").contains("dummy-token"));
        f.connection.api_endpoint = "http://example.com/v1".into();
        assert!(f.catalog(|_| String::new()).is_err());
    }
    #[test]
    fn yandex_catalog_has_no_credentials() {
        let s = Settings::default();
        let f = ModelForm {
            item: Model {
                provider: "Yandex".into(),
                model_name: "x".into(),
                streaming: false,
            },
            connection: connection(&s, "Yandex"),
            token: "dummy".into(),
        };
        assert!(f
            .catalog(|_| panic!("do not read secrets for local catalog"))
            .unwrap()
            .access_token
            .is_empty());
    }
    #[test]
    fn preserves_unicode_multiline_in_both_directions() {
        let text = "Слоним · 🌍\n中\n<текст>\n";
        let win = as_windows(text);
        assert_eq!(as_plain(&win), text);
        assert_eq!(as_windows(&win), win);
    }
    #[test]
    fn all_bundled_providers_supported_by_editor() {
        for p in Settings::default().providers.keys() {
            assert!(PROVIDERS.contains(&p.as_str()));
        }
    }
}
