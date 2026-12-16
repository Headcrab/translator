//! Preferences transactions independent of AppKit. The window stages all
//! changes here; only Save writes to disk, and keys never enter Settings.
use std::collections::BTreeMap;
use translator_native::{
    config::{self, Config, Model, Prompt, Provider, Settings},
    llm,
};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Models,
    Prompts,
    Languages,
}
impl Kind {
    pub const ALL: [Self; 3] = [Self::Models, Self::Prompts, Self::Languages];
    pub fn from_page(page: usize) -> Option<Self> {
        Self::ALL.get(page).copied()
    }
    pub fn index(self) -> usize {
        self as usize
    }
    pub fn new_title(self) -> &'static str {
        match self {
            Self::Models => "Новая модель",
            Self::Prompts => "Новый промпт",
            Self::Languages => "Новый язык",
        }
    }
}

#[derive(Clone, PartialEq, Eq, Default)]
pub struct ModelFields {
    pub model: Model,
    pub link: Provider,
}

impl ModelFields {
    pub fn validate(&self, secret: &str, catalog: bool) -> Result<(), String> {
        let local = self.model.provider.eq_ignore_ascii_case("Custom")
            && llm::is_loopback(self.link.api_endpoint.trim());
        let yandex = self.model.provider.eq_ignore_ascii_case("Yandex");
        let key = self.link.access_token_env.trim();
        if !config::valid_env_key(key) && !(local && key.is_empty() && secret.is_empty()) {
            return Err("Нужно имя переменной (например, OPENAI_API_KEY), а не ключ.".into());
        }
        if secret.contains(['\r', '\n', '\0']) || !secret.is_empty() && secret.trim().is_empty() {
            return Err("Уберите пробелы и переносы строки из ключа.".into());
        }
        let url = self.link.api_endpoint.trim();
        if !url.is_empty() || self.model.provider.eq_ignore_ascii_case("Custom") {
            llm::validate_endpoint(url)?;
        }
        if !catalog && self.model.model_name.trim().is_empty() {
            return Err("Введите ID модели или выберите модель из каталога.".into());
        }
        if !catalog && yandex && self.link.folder_id.trim().is_empty() {
            return Err("Для Яндекса укажите Folder ID.".into());
        }
        Ok(())
    }
    pub fn catalog_request(&self, secret: &str) -> Result<llm::Model, String> {
        self.validate(secret, true)?;
        let yandex = self.model.provider.eq_ignore_ascii_case("Yandex");
        let local = self.model.provider.eq_ignore_ascii_case("Custom")
            && llm::is_loopback(&self.link.api_endpoint);
        if secret.trim().is_empty() && !yandex && !local {
            return Err("Каталог требует ключ. Можно ввести ID модели вручную.".into());
        }
        Ok(llm::Model {
            provider: self.model.provider.clone(),
            model_name: self.model.model_name.trim().to_string(),
            api_endpoint: self.link.api_endpoint.trim().to_string(),
            folder_id: self.link.folder_id.trim().to_string(),
            access_token: if yandex {
                String::new()
            } else {
                secret.trim().to_string()
            },
            streaming: self.model.streaming,
        })
    }
}

/// A row selection is explicit; no guessing after sorting, deletion or edits.
pub struct Draft {
    pub settings: Settings,
    pub keys: BTreeMap<String, String>,
    selected: [Option<usize>; 3],
}

fn replace<T>(list: &mut Vec<T>, index: Option<usize>, item: T) -> usize {
    if let Some(i) = index.filter(|&i| i < list.len()) {
        list[i] = item;
        i
    } else {
        list.push(item);
        list.len() - 1
    }
}

impl Draft {
    pub fn new(s: &Settings) -> Self {
        let selected = [
            s.models
                .available
                .iter()
                .position(|x| Some(x) == s.current_model()),
            s.prompts
                .available
                .iter()
                .position(|x| Some(x) == s.current_prompt()),
            s.languages
                .available
                .iter()
                .position(|x| x == &s.languages.current),
        ];
        Self {
            settings: s.clone(),
            selected,
            keys: BTreeMap::new(),
        }
    }
    pub fn active(&self, k: Kind) -> Option<usize> {
        self.selected[k.index()]
    }
    pub fn count(&self, k: Kind) -> usize {
        let s = &self.settings;
        match k {
            Kind::Models => s.models.available.len(),
            Kind::Prompts => s.prompts.available.len(),
            Kind::Languages => s.languages.available.len(),
        }
    }
    pub fn titles(&self, k: Kind) -> Vec<String> {
        let s = &self.settings;
        let mut labels = match k {
            Kind::Models => s
                .models
                .available
                .iter()
                .map(|x| format!("{} · {}", x.provider, x.model_name))
                .collect(),
            Kind::Prompts => s.prompts.available.iter().map(|x| x.name.clone()).collect(),
            Kind::Languages => s.languages.available.clone(),
        };
        if self.active(k).is_none() {
            labels.push(k.new_title().to_string());
        }
        labels
    }
    pub fn select(&mut self, k: Kind, index: Option<usize>) {
        let index = index.filter(|&i| i < self.count(k));
        self.selected[k.index()] = index;
        let s = &mut self.settings;
        // An empty editor represents the new/draft row. Leaving it unmodified
        // must not clear a previously active model, prompt or language.
        if let Some(i) = index {
            match k {
                Kind::Models => s.models.current = Some(s.models.available[i].key()),
                Kind::Prompts => s.prompts.current = Some(s.prompts.available[i].clone()),
                Kind::Languages => s.languages.current = s.languages.available[i].clone(),
            }
        }
    }
    pub fn remove(&mut self, k: Kind) -> Result<(), String> {
        let Some(i) = self.active(k) else {
            self.select(k, self.count(k).checked_sub(1));
            return Ok(());
        };
        if k == Kind::Languages && self.count(k) <= 1 {
            return Err("Оставьте хотя бы один язык.".into());
        }
        let s = &mut self.settings;
        match k {
            Kind::Models => {
                s.models.available.remove(i);
                if s.models.available.is_empty() {
                    s.models.current = None;
                }
            }
            Kind::Prompts => {
                s.prompts.available.remove(i);
                if s.prompts.available.is_empty() {
                    s.prompts.current = None;
                }
            }
            Kind::Languages => {
                s.languages.available.remove(i);
            }
        }
        let j = self.count(k).checked_sub(1).map(|x| x.min(i));
        self.select(k, j);
        Ok(())
    }
    pub fn reorder(&mut self, k: Kind, by: isize) {
        let Some(i) = self.active(k) else { return };
        let j = i.saturating_add_signed(by).min(self.count(k) - 1);
        let s = &mut self.settings;
        match k {
            Kind::Models => s.models.available.swap(i, j),
            Kind::Prompts => s.prompts.available.swap(i, j),
            Kind::Languages => s.languages.available.swap(i, j),
        }
        self.select(k, Some(j));
    }
    pub fn provider(&self, name: &str) -> Provider {
        self.settings
            .providers
            .get(name)
            .cloned()
            .unwrap_or_else(|| Provider {
                access_token_env: "CUSTOM_API_KEY".into(),
                api_endpoint: "http://127.0.0.1:11434/v1/chat/completions".into(),
                folder_id: String::new(),
            })
    }
    pub fn model_fields(&self) -> ModelFields {
        let model = self
            .active(Kind::Models)
            .and_then(|i| self.settings.models.available.get(i))
            .cloned()
            .unwrap_or_else(|| Model {
                provider: self
                    .settings
                    .current_model()
                    .map(|x| x.provider.clone())
                    .unwrap_or_else(|| "OpenAI".into()),
                streaming: true,
                ..Model::default()
            });
        let link = self.provider(&model.provider);
        ModelFields { model, link }
    }
    pub fn prompt(&self) -> Prompt {
        self.active(Kind::Prompts)
            .and_then(|i| self.settings.prompts.available.get(i))
            .cloned()
            .unwrap_or_default()
    }
    pub fn language(&self) -> String {
        self.active(Kind::Languages)
            .and_then(|i| self.settings.languages.available.get(i))
            .cloned()
            .unwrap_or_default()
    }
    pub fn secret(&self, c: &Config, variable: &str) -> String {
        self.keys
            .get(variable.trim())
            .cloned()
            .unwrap_or_else(|| c.env_value(variable.trim()))
    }
    pub fn set_model(&mut self, mut input: ModelFields, secret: &str) -> Result<(), String> {
        input.validate(secret, false)?;
        let i = self.active(Kind::Models);
        let m = &mut input.model;
        m.model_name = m.model_name.trim().to_string();
        if self
            .settings
            .models
            .available
            .iter()
            .enumerate()
            .any(|(j, x)| {
                Some(j) != i
                    && x.provider.eq_ignore_ascii_case(&m.provider)
                    && x.model_name == m.model_name
            })
        {
            return Err("Такая модель у этого провайдера уже есть.".into());
        }
        let link = &mut input.link;
        link.access_token_env = link.access_token_env.trim().to_string();
        link.api_endpoint = link.api_endpoint.trim().to_string();
        link.folder_id = link.folder_id.trim().to_string();
        if !secret.is_empty() {
            self.keys
                .insert(link.access_token_env.clone(), secret.trim().into());
        }
        self.settings
            .providers
            .insert(m.provider.clone(), input.link);
        let j = replace(&mut self.settings.models.available, i, input.model);
        self.select(Kind::Models, Some(j));
        Ok(())
    }
    pub fn set_prompt(&mut self, mut p: Prompt) -> Result<(), String> {
        let i = self.active(Kind::Prompts);
        p.name = p.name.trim().to_string();
        if p.name.is_empty() || p.text.trim().is_empty() {
            return Err("Укажите название и текст промпта.".into());
        }
        if self
            .settings
            .prompts
            .available
            .iter()
            .enumerate()
            .any(|(j, x)| Some(j) != i && p.name.to_lowercase() == x.name.to_lowercase())
        {
            return Err("Промпт с таким названием уже есть.".into());
        }
        let j = replace(&mut self.settings.prompts.available, i, p);
        self.select(Kind::Prompts, Some(j));
        Ok(())
    }
    pub fn set_language(&mut self, value: &str) -> Result<(), String> {
        let name = value.trim();
        let i = self.active(Kind::Languages);
        if name.is_empty() {
            return Err("Укажите название языка.".into());
        }
        if self
            .settings
            .languages
            .available
            .iter()
            .enumerate()
            .any(|(j, x)| Some(j) != i && name.to_lowercase() == x.to_lowercase())
        {
            return Err("Такой язык уже есть.".into());
        }
        let j = replace(&mut self.settings.languages.available, i, name.into());
        self.select(Kind::Languages, Some(j));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Kind::*;
    #[test]
    fn new_reordered_and_deleted_rows_preserve_index_and_selection() {
        let mut d = Draft::new(&Settings::default());
        let n = d.count(Languages);
        d.select(Languages, None);
        assert!(d.set_language(" русский ").is_err());
        assert_eq!(d.count(Languages), n);
        d.set_language("  Беларуская ").unwrap();
        assert_eq!(d.settings.languages.current, "Беларуская");
        d.reorder(Languages, -1);
        assert_eq!(d.active(Languages), Some(n - 1));
        assert_eq!(d.settings.languages.available[n - 1], "Беларуская");
        d.remove(Languages).unwrap();
        assert_eq!(d.count(Languages), n);
        while d.count(Languages) > 1 {
            d.remove(Languages).unwrap();
        }
        assert!(d.remove(Languages).is_err());
    }
    #[test]
    fn updated_prompt_and_empty_list() {
        let mut d = Draft::new(&Settings::default());
        d.select(Prompts, None);
        let p = Prompt {
            name: "Словарь".into(),
            text: "{language} · δοκιμή 👩🏽‍💻".into(),
        };
        d.set_prompt(p.clone()).unwrap();
        d.reorder(Prompts, -1);
        assert_eq!(d.settings.current_prompt(), Some(&p));
        while d.count(Prompts) > 0 {
            d.remove(Prompts).unwrap();
        }
        assert!(d.settings.current_prompt().is_none());
        d.set_prompt(p.clone()).unwrap();
        assert_eq!(d.settings.current_prompt(), Some(&p));
    }
    #[test]
    fn provider_and_secret_are_staged_separately() {
        let s = Settings::default();
        let mut d = Draft::new(&s);
        let mut input = d.model_fields();
        input.link.access_token_env = "FAKE_VAR".into();
        input.model.model_name = "model-a".into();
        d.set_model(input.clone(), "test-key").unwrap();
        assert_eq!(d.keys["FAKE_VAR"], "test-key");
        assert_eq!(d.settings.current_model().unwrap().model_name, "model-a");
        assert_ne!(s.current_model().unwrap().model_name, "model-a");
        d.select(Models, None);
        assert!(d.set_model(input, "duplicate").is_err());
        assert_eq!(d.keys["FAKE_VAR"], "test-key");
        assert!(d.set_model(d.model_fields(), "secret\nline").is_err());
    }
    #[test]
    fn catalog_avoids_key_for_local_and_yandex() {
        let d = Draft::new(&Settings::default());
        let mut m = d.model_fields();
        m.model.provider = "Custom".into();
        m.link = d.provider("Custom");
        m.link.access_token_env.clear();
        assert!(m.catalog_request("").unwrap().access_token.is_empty());
        m.link.api_endpoint = "https://example.invalid".into();
        assert!(m.catalog_request("").is_err());
        m.model.provider = "Yandex".into();
        m.link = d.provider("Yandex");
        assert!(m
            .catalog_request("not-for-network")
            .unwrap()
            .access_token
            .is_empty());
        assert!(m.validate("", false).is_err());
    }
}
