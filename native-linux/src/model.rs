//! Native model editor, password entry, and a cancellable provider catalog.
use crate::{
    chooser::Chooser,
    settings::{put, Draft},
    widgets::*,
    Ui,
};
use gtk::{
    gdk,
    glib::{self, Propagation},
    prelude::*,
    ResponseType as Response,
};
use std::{
    collections::{BTreeMap, HashSet},
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};
use translator_native::{
    config::{self, Model, Provider},
    llm,
};

const PROVIDERS: &[&str] = &[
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
const CATALOG: Response = Response::Other(101);
const RELOAD: Response = Response::Other(102);
static NEXT: AtomicU64 = AtomicU64::new(1);

struct Values {
    item: Model,
    connection: Provider,
    token: String,
}

impl Values {
    fn validate(&self, for_catalog: bool) -> Result<(), String> {
        let endpoint = &self.connection.api_endpoint;
        let key = &self.connection.access_token_env;
        let local = self.item.provider == "Custom" && llm::is_loopback(endpoint);
        if !config::valid_env_key(key) && !(local && key.is_empty() && self.token.is_empty()) {
            return Err(
                "Укажите имя переменной, например OPENAI_API_KEY. Сам ключ вводится в поле ниже."
                    .into(),
            );
        }
        if self.token.contains(['\r', '\n', '\0'])
            || (!self.token.is_empty() && self.token.trim().is_empty())
        {
            return Err("Ключ не должен быть пустым или содержать переносы строк.".into());
        }
        if !endpoint.is_empty() || self.item.provider == "Custom" {
            llm::validate_endpoint(endpoint)?;
        }
        if !for_catalog {
            if self.item.model_name.is_empty() {
                return Err("Введите ID модели или выберите модель из каталога.".into());
            }
            if self.item.provider == "Yandex" && self.connection.folder_id.is_empty() {
                return Err("Укажите Folder ID в Yandex Cloud.".into());
            }
        }
        Ok(())
    }

    fn changed(&self, old: &Values) -> bool {
        self.item != old.item || self.connection != old.connection || self.token != old.token
    }

    fn request(&self, draft: &Draft) -> Result<llm::Model, String> {
        self.validate(true)?;
        let local =
            self.item.provider == "Custom" && llm::is_loopback(&self.connection.api_endpoint);
        let yandex = self.item.provider == "Yandex";
        let access_token = if yandex {
            String::new()
        } else if self.token.is_empty() {
            draft.key(&self.connection.access_token_env)
        } else {
            self.token.trim().to_owned()
        };
        if !local && !yandex && access_token.is_empty() {
            return Err("Для загрузки каталога нужен ключ. Можно ввести ID модели вручную.".into());
        }
        Ok(llm::Model {
            provider: self.item.provider.clone(),
            model_name: self.item.model_name.clone(),
            streaming: self.item.streaming,
            api_endpoint: self.connection.api_endpoint.clone(),
            folder_id: self.connection.folder_id.clone(),
            access_token,
        })
    }

    fn apply(
        self,
        parent: &gtk::Dialog,
        draft: &mut Draft,
        pos: Option<usize>,
    ) -> Result<bool, String> {
        self.validate(false)?;
        if draft
            .settings
            .models
            .available
            .iter()
            .enumerate()
            .any(|(i, m)| {
                Some(i) != pos
                    && m.provider.eq_ignore_ascii_case(&self.item.provider)
                    && m.model_name == self.item.model_name
            })
        {
            return Err(
                "Эта модель уже добавлена. Выберите её в списке и нажмите «Изменить».".into(),
            );
        }
        if !self.token.is_empty() {
            let name = &self.connection.access_token_env;
            if !draft.key(name).is_empty() && !confirm(parent, "Заменить сохранённый ключ?",
                &format!("Будет обновлена переменная {name} в .env. Это повлияет на все модели, которые её используют."), "Заменить") {
                return Ok(false);
            }
            draft.env.insert(name.clone(), self.token.trim().to_owned());
        }
        let s = &mut draft.settings;
        s.providers
            .insert(self.item.provider.clone(), self.connection);
        s.models.current = Some(self.item.key());
        put(&mut s.models.available, pos, self.item);
        Ok(true)
    }
}

fn provider_settings(settings: &BTreeMap<String, Provider>, name: &str) -> Provider {
    settings.get(name).cloned().unwrap_or_else(|| Provider {
        access_token_env: format!("{}_API_KEY", name.to_ascii_uppercase()),
        ..Provider::default()
    })
}

pub(crate) fn edit(ui: &Ui, parent: &gtk::Dialog, draft: &mut Draft, pos: Option<usize>) -> bool {
    let s = &draft.settings;
    let original = pos
        .map(|i| s.models.available[i].clone())
        .unwrap_or_else(|| Model {
            provider: s
                .current_model()
                .map(|m| m.provider.clone())
                .unwrap_or_else(|| "OpenAI".into()),
            streaming: true,
            ..Model::default()
        });
    let first = provider_settings(&s.providers, &original.provider);
    let demo = ui.controller.borrow().demo;
    let (heading, accept) = if pos.is_some() {
        ("Изменить модель", "Применить")
    } else {
        ("Новая модель", "Добавить")
    };
    let dlg = dialog(parent, heading, accept);
    dlg.set_default_size(620, -1);
    let body = dlg.content_area();
    let form = form();
    body.pack_start(&title("Модель"), false, false, 0);
    let provider = combo(20);
    for name in PROVIDERS {
        provider.append(Some(name), name);
    }
    if !provider.set_active_id(Some(&original.provider)) {
        provider.append(Some(&original.provider), &original.provider);
        provider.set_active_id(Some(&original.provider));
    }
    form_row(&form, 0, "_Провайдер", &provider);
    let id = field(&original.model_name, "Например, gpt-4o");
    let catalog_button = action(
        "Каталог…",
        "system-search-symbolic",
        "Выбрать модель из каталога (Ctrl+K)",
    );
    catalog_button.connect_clicked(glib::clone!(@weak dlg => move |_| dlg.response(CATALOG)));
    let id_row = row(6);
    id_row.pack_start(&id, true, true, 0);
    id_row.pack_start(&catalog_button, false, false, 0);
    form_row(&form, 1, "ID модели", &id_row);
    let streaming = gtk::CheckButton::with_label("Показывать ответ по мере поступления");
    streaming.set_active(original.streaming);
    form.attach(&streaming, 1, 2, 1, 1);
    body.pack_start(&form, false, false, 0);
    body.pack_start(
        &gtk::Separator::new(gtk::Orientation::Horizontal),
        false,
        false,
        2,
    );
    body.pack_start(&title("Подключение"), false, false, 0);
    let connection = crate::widgets::form();
    let endpoint = field(&first.api_endpoint, "Стандартный адрес провайдера");
    form_row(&connection, 0, "_Адрес API", &endpoint);
    let folder = field(&first.folder_id, "Каталог в Yandex Cloud");
    let folder_label = label("Folder ID");
    connection.attach(&folder_label, 0, 1, 1, 1);
    connection.attach(&folder, 1, 1, 1, 1);
    let env_key = field(
        &first.access_token_env,
        "Имя переменной, например OPENAI_API_KEY",
    );
    form_row(&connection, 2, "_Переменная ключа", &env_key);
    let new_token = field("", "");
    new_token.set_input_purpose(gtk::InputPurpose::Password);
    new_token.set_visibility(false);
    new_token.set_sensitive(!demo);
    new_token.set_tooltip_text(Some(
        "Введите новый ключ (Ctrl+L). Сохранённые ключи не отображаются.",
    ));
    form_row(&connection, 3, "_Новый API-ключ", &new_token);
    let labels = gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal);
    for grid in [&form, &connection] {
        for i in 0..4 {
            if let Some(label) = grid.child_at(0, i) {
                labels.add_widget(&label);
            }
        }
    }
    body.pack_start(&connection, false, false, 0);
    let explanation = note(if demo {
        "В демо ключи и сеть отключены. Можно выбрать сохранённый ID модели."
    } else {
        "Подключение общее для всех моделей провайдера. Ключ записывается в .env только при сохранении настроек."
    });
    body.pack_start(&explanation, false, false, 0);
    let mut keys = draft.env.keys().cloned().collect::<HashSet<_>>();
    for p in s.providers.values() {
        if !draft.key(&p.access_token_env).is_empty() {
            keys.insert(p.access_token_env.clone());
        }
    }
    let placeholder = glib::clone!(@weak new_token => move |entry: &gtk::Entry| {
        let msg = if demo { "Недоступно в демо" } else if keys.contains(entry.text().trim()) {
            "Уже задан. Оставьте пустым, чтобы сохранить его"
        } else { "Не задан. Можно добавить позднее" };
        new_token.set_placeholder_text(Some(msg));
    });
    placeholder(&env_key);
    env_key.connect_changed(placeholder);
    let providers = s.providers.clone();
    let old = original.clone();
    provider.connect_changed(glib::clone!(@weak endpoint, @weak new_token, @weak id,
        @weak folder, @weak folder_label, @weak env_key => move |w| {
        let name = w.active_id().unwrap_or_default();
        let c = provider_settings(&providers, &name);
        new_token.set_text("");
        env_key.set_text(&c.access_token_env);
        endpoint.set_text(&c.api_endpoint);
        folder.set_text(&c.folder_id);
        let yandex = name == "Yandex";
        folder.set_visible(yandex);
        folder_label.set_visible(yandex);
        if name == old.provider { id.set_text(&old.model_name); } else { id.set_text(""); }
    }));
    let values = || Values {
        item: Model {
            provider: provider.active_id().unwrap_or_default().to_string(),
            model_name: id.text().trim().to_string(),
            streaming: streaming.is_active(),
        },
        connection: Provider {
            api_endpoint: endpoint.text().trim().to_owned(),
            folder_id: folder.text().trim().to_owned(),
            access_token_env: env_key.text().trim().to_owned(),
        },
        token: new_token.text().to_string(),
    };
    let initial = values();
    let token_field = new_token.downgrade();
    dlg.connect_key_press_event(move |dlg, event| {
        if !event.state().contains(gdk::ModifierType::CONTROL_MASK) {
            return Propagation::Proceed;
        }
        use gdk::keys::constants as key;
        match event.keyval() {
            key::k => dlg.response(CATALOG),
            key::l => {
                if let Some(field) = token_field.upgrade() {
                    field.grab_focus();
                }
            }
            key::Return | key::KP_Enter => dlg.response(Response::Ok),
            _ => return Propagation::Proceed,
        }
        Propagation::Stop
    });
    dlg.show_all();
    folder_label.set_visible(original.provider == "Yandex");
    folder.set_visible(original.provider == "Yandex");
    if pos.is_none() {
        provider.grab_focus();
    } else if !demo && draft.key(&first.access_token_env).is_empty() {
        new_token.grab_focus();
    } else {
        id.grab_focus();
        id.select_region(0, -1);
    }
    let accepted = loop {
        let answer = dlg.run();
        let input = values();
        match answer {
            CATALOG => {
                if let Some(model) = catalog(ui, &dlg, draft, &input) {
                    id.set_text(&model);
                }
            }
            Response::Ok => match input.apply(&dlg, draft, pos) {
                Ok(true) => break true,
                Ok(false) => continue,
                Err(e) => error(&dlg, &e),
            },
            _ => {
                if !input.changed(&initial)
                    || confirm(
                        &dlg,
                        "Отменить изменения?",
                        "Изменения модели не будут сохранены.",
                        "Отменить изменения",
                    )
                {
                    break false;
                }
            }
        }
    };
    new_token.set_text("");
    dlg.close();
    accepted
}

fn catalog(ui: &Ui, parent: &gtk::Dialog, draft: &Draft, input: &Values) -> Option<String> {
    let provider = &input.item.provider;
    let dlg = dialog(parent, &format!("Каталог · {provider}"), "Выбрать");
    dlg.set_default_size(640, 485);
    let list = Chooser::new(
        &dlg,
        Response::Ok,
        &["ID модели", "Описание"],
        "Поиск по ID или названию",
    );
    let header = row(8);
    let refresh = action(
        "Обновить",
        "view-refresh-symbolic",
        "Повторить запрос каталога",
    );
    let state = note("");
    let spinner = gtk::Spinner::new();
    header.pack_start(&spinner, false, false, 0);
    header.pack_start(&state, true, true, 0);
    header.pack_end(&refresh, false, false, 0);
    let demo = ui.controller.borrow().demo;
    dlg.content_area().pack_start(&header, false, false, 0);
    dlg.content_area().pack_start(&list.area, true, true, 0);
    refresh.connect_clicked(glib::clone!(@weak dlg => move |_| dlg.response(RELOAD)));
    dlg.show_all();
    list.search.grab_focus();
    let saved = draft
        .settings
        .models
        .available
        .iter()
        .filter(|m| &m.provider == provider)
        .map(|m| m.model_name.clone())
        .collect::<Vec<_>>();
    let preload = |list: &Chooser| {
        list.reset();
        for (i, name) in saved.iter().enumerate() {
            list.append(i, name, "Добавлена", "", name);
            if name == &input.item.model_name {
                list.select(i);
            }
        }
    };
    let mut chosen = None;
    'reload: loop {
        preload(&list);
        spinner.hide();
        refresh.set_sensitive(!demo);
        let mut timer = None;
        if demo {
            state.set_text("В демо доступны только сохранённые модели.");
        } else {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let request = input.request(draft).and_then(|model| {
                let changed_key = draft
                    .settings
                    .providers
                    .get(provider)
                    .is_some_and(|p| p.access_token_env != input.connection.access_token_env);
                if !ui.authorize(&dlg, &model, changed_key && !model.access_token.is_empty()) {
                    return Err("Запрос отменён.".into());
                }
                ui.catalog.borrow_mut().take();
                ui.controller.borrow_mut().list_models(id, model)
            });
            match request {
                Err(e) => state.set_text(&e),
                Ok(()) => {
                    refresh.set_sensitive(false);
                    spinner.show();
                    spinner.start();
                    state.set_text("Загружаю каталог…");
                    let queue = ui.catalog.clone();
                    let list = list.clone();
                    let saved = saved.clone();
                    timer = Some(glib::timeout_add_local(
                        Duration::from_millis(45),
                        glib::clone!(@weak spinner, @weak state, @weak refresh => @default-return glib::ControlFlow::Break, move || {
                            let Some((received, result)) = queue.borrow_mut().take() else { return glib::ControlFlow::Continue; };
                            if received != id { return glib::ControlFlow::Continue; }
                            spinner.stop();
                            spinner.hide();
                            refresh.set_sensitive(true);
                            match result {
                                Ok(items) => {
                                    let mut names: HashSet<_> = saved.iter().cloned().collect();
                                    for item in items {
                                        if item.model_name.trim().is_empty() || item.model_name.chars().any(char::is_control)
                                           || !names.insert(item.model_name.clone()) { continue; }
                                        let desc = item.description.chars().filter(|c| *c != '\0').take(500).collect::<String>();
                                        let display = item.name.replace('\0', "");
                                        list.append(names.len()-1, &item.model_name, &display, "", &desc);
                                    }
                                    state.set_text(&format!("В списке: {}. Выберите модель.", names.len()));
                                }
                                Err(e) => state.set_text(&e),
                            }
                            // The owning dialog removes this source on every dismissal.
                            glib::ControlFlow::Continue
                        }),
                    ));
                }
            }
        }
        loop {
            let response = dlg.run();
            if response == Response::Ok {
                chosen = list.selected_name();
                if chosen.is_none() {
                    state.set_text("Выберите строку в списке.");
                    continue;
                }
            }
            if let Some(source) = timer.take() {
                source.remove();
            }
            ui.controller.borrow_mut().cancel_catalog();
            ui.catalog.borrow_mut().take();
            if response == RELOAD {
                continue 'reload;
            }
            break 'reload;
        }
    }
    dlg.close();
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;
    fn local() -> Values {
        Values {
            item: Model {
                provider: "Custom".into(),
                model_name: "fixture".into(),
                streaming: true,
            },
            connection: Provider {
                api_endpoint: "http://localhost:12345/v1".into(),
                ..Default::default()
            },
            token: String::new(),
        }
    }
    #[test]
    fn only_anonymous_custom_loopback_can_omit_env() {
        let mut v = local();
        assert!(v.validate(false).is_ok());
        v.connection.api_endpoint = "https://example.org/v1".into();
        assert!(v.validate(false).is_err());
        v.connection.access_token_env = "MODEL_API_KEY".into();
        assert!(v.validate(false).is_ok());
        v.token = "invalid\nsecret".into();
        assert!(v.validate(false).is_err());
    }
    #[test]
    fn yandex_requires_folder_only_for_translation() {
        let mut v = local();
        v.item.provider = "Yandex".into();
        v.connection.access_token_env = "YANDEX_API_KEY".into();
        assert!(v.validate(true).is_ok());
        assert!(v.validate(false).is_err());
    }
}
