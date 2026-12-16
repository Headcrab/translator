//! Shared Rust application services, independent of toolkit or display server.
pub mod config;
pub mod desktop;
pub mod llm;

use config::{Config, Settings};
use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, File, OpenOptions},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{channel, Receiver, Sender},
        Arc,
    },
    thread,
    time::{Duration, Instant, SystemTime},
};

pub const NAME: &str = "Translator Rust";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const REPOSITORY: &str = "https://github.com/Headcrab/translator";
pub const EXAMPLE: &str = "The new control panel is ready for testing. Please confirm that the alarm is acknowledged before restarting the pump.";
const EXAMPLE_RU: &str = "Новая панель управления готова к испытаниям. Прежде чем перезапускать насос, убедитесь, что аварийный сигнал квитирован.";

pub fn icon_rgba() -> (Vec<u8>, u32, u32) {
    let image = image::load_from_memory(include_bytes!("../assets/icon.png"))
        .expect("bundled PNG")
        .into_rgba8();
    let small = image::imageops::resize(&image, 64, 64, image::imageops::FilterType::Lanczos3);
    (small.into_raw(), 64, 64)
}

pub enum Event {
    Changed,
    Models(u64, Result<Vec<llm::ModelInfo>, String>),
}

enum Update {
    Delta(u64, String),
    Result(u64, Result<String, String>, Duration),
    Models(u64, u64, Result<Vec<llm::ModelInfo>, String>),
}

#[derive(Hash, Eq, PartialEq)]
struct Connection {
    provider: String,
    address: String,
    folder: String,
}

impl From<&llm::Model> for Connection {
    fn from(m: &llm::Model) -> Self {
        Self {
            provider: m.provider.clone(),
            address: m.api_endpoint.clone(),
            folder: m.folder_id.clone(),
        }
    }
}

pub struct Controller {
    pub config: Config,
    pub source: String,
    pub translation: String,
    pub status: String,
    pub is_error: bool,
    pub demo: bool,
    client: Result<llm::Client, String>,
    channel: Sender<Update>,
    receiver: Receiver<Update>,
    wake: Arc<dyn Fn() + Send + Sync>,
    request: Option<(u64, Arc<AtomicBool>)>,
    catalog: Option<(u64, Arc<AtomicBool>)>,
    sequence: u64,
    allowed_connections: HashSet<Connection>,
}

impl Controller {
    pub fn load(demo: bool) -> Result<Self, String> {
        let (config, issue) = if demo {
            (Config::temporary_demo()?, None)
        } else {
            match Config::load() {
                Ok(c) => (c, None),
                Err(err) => (
                    Config::recovery()?,
                    Some(format!(
                        "Профиль не прочитан. Открыт отдельный профиль восстановления. {err}"
                    )),
                ),
            }
        };
        let (tx, rx) = channel();
        let is_error = issue.is_some();
        let status = issue.unwrap_or_else(|| {
            if demo {
                "Демо без сети: переведите готовый пример.".into()
            } else if config.imported_from.is_some() {
                "Прочитан прежний профиль. Исходный файл сохранён.".into()
            } else {
                "Готов к переводу".into()
            }
        });
        Ok(Self {
            config,
            source: if demo { EXAMPLE.into() } else { String::new() },
            translation: String::new(),
            status,
            is_error,
            demo,
            client: if demo {
                Err("Демо без сети".into())
            } else {
                llm::Client::new()
            },
            channel: tx,
            receiver: rx,
            wake: Arc::new(|| {}),
            request: None,
            catalog: None,
            sequence: 0,
            allowed_connections: HashSet::new(),
        })
    }

    pub fn set_waker(&mut self, wake: impl Fn() + Send + Sync + 'static) {
        self.wake = Arc::new(wake);
    }

    pub fn is_busy(&self) -> bool {
        self.request.is_some()
    }

    pub fn set_status(&mut self, text: impl Into<String>, error: bool) {
        self.status = text.into();
        self.is_error = error;
    }

    pub fn capture(&mut self, text: String) {
        self.cancel();
        self.source = text;
        self.translation.clear();
        self.set_status(
            "Выделенный текст вставлен. Чтобы отправить его, нажмите «Перевести».",
            false,
        );
    }

    pub fn current_model(&self) -> Option<llm::Model> {
        let m = self.config.settings.current_model()?;
        let p = self.config.settings.providers.get(&m.provider)?;
        Some(llm::Model {
            provider: m.provider.clone(),
            model_name: m.model_name.clone(),
            api_endpoint: p.api_endpoint.clone(),
            access_token: self.config.token(&m.provider),
            folder_id: p.folder_id.clone(),
            streaming: m.streaming,
        })
    }

    pub fn needs_consent(&self, model: &llm::Model) -> bool {
        let changed = self
            .config
            .settings
            .providers
            .get(&model.provider)
            .is_none_or(|p| p.api_endpoint != model.api_endpoint || p.folder_id != model.folder_id);
        (changed
            || self.config.settings.uses_custom_connection(&model.provider)
            || (!model.access_token.is_empty()
                && model.access_token != self.config.token(&model.provider)))
            && !(llm::is_loopback(&model.api_endpoint) && model.access_token.trim().is_empty())
            && !self.allowed_connections.contains(&Connection::from(model))
    }

    pub fn approve(&mut self, model: &llm::Model) {
        self.allowed_connections.insert(Connection::from(model));
    }

    pub fn connection_label(model: &llm::Model) -> String {
        let origin = if model.api_endpoint.trim().is_empty() {
            "стандартный адрес провайдера".into()
        } else {
            reqwest::Url::parse(&model.api_endpoint)
                .ok()
                .map(|u| u.origin().ascii_serialization())
                .unwrap_or_else(|| "неверный адрес".into())
        };
        format!("{} · {origin}", model.provider)
    }

    pub fn start(&mut self) -> Result<(), String> {
        if self.is_busy() {
            return Err("Перевод уже выполняется.".into());
        }
        if self.source.trim().is_empty() {
            return Err("Введите или вставьте исходный текст.".into());
        }
        let work = if self.demo {
            None
        } else {
            let m = self
                .current_model()
                .ok_or("Выберите модель в настройках.")?;
            if self.needs_consent(&m) {
                return Err("Сначала подтвердите нестандартное подключение.".into());
            }
            if m.access_token.trim().is_empty()
                && !(m.provider.eq_ignore_ascii_case("custom") && llm::is_loopback(&m.api_endpoint))
            {
                return Err(format!(
                    "Нет API-ключа для {}. Добавьте его в настройках.",
                    m.provider
                ));
            }
            Some((self.client.as_ref().map_err(Clone::clone)?.clone(), m))
        };
        let text = self.source.clone();
        let lang = self.config.settings.languages.current.clone();
        let prompt = self
            .config
            .settings
            .current_prompt()
            .map(|p| p.text.clone())
            .unwrap_or_else(|| self.config.settings.system_prompt.clone());
        self.sequence = self.sequence.wrapping_add(1);
        let id = self.sequence;
        let flag = Arc::new(AtomicBool::new(false));
        self.request = Some((id, flag.clone()));
        self.translation.clear();
        self.set_status("Перевожу…", false);
        let started = Instant::now();
        let tx = self.channel.clone();
        let wake = self.wake.clone();
        thread::spawn(move || {
            let deliver = |chunk: &str| {
                if flag.load(Ordering::Relaxed) {
                    return false;
                }
                let valid = tx.send(Update::Delta(id, chunk.to_owned())).is_ok();
                if valid {
                    wake();
                }
                valid
            };
            let result = if let Some((client, model)) = work {
                client.translate_cancelable(&model, &text, &lang, &prompt, &flag, deliver)
            } else if lang == "Русский" && text.trim() == EXAMPLE {
                for word in EXAMPLE_RU.split_inclusive(' ') {
                    if !deliver(word) {
                        return;
                    }
                    thread::sleep(Duration::from_millis(18));
                }
                Ok(EXAMPLE_RU.into())
            } else {
                Err("В демо доступен только встроенный образец на русский.".into())
            };
            if tx
                .send(Update::Result(id, result, started.elapsed()))
                .is_ok()
            {
                wake();
            }
        });
        Ok(())
    }

    pub fn cancel(&mut self) {
        if let Some((_, flag)) = self.request.take() {
            flag.store(true, Ordering::Relaxed);
            self.set_status("Перевод отменён. Полученный текст сохранён.", false);
        }
    }

    pub fn cancel_catalog(&mut self) {
        if let Some((_, flag)) = self.catalog.take() {
            flag.store(true, Ordering::Relaxed);
        }
    }

    pub fn list_models(&mut self, id: u64, model: llm::Model) -> Result<(), String> {
        if self.demo {
            return Err("В демо сеть отключена.".into());
        }
        if self.needs_consent(&model) {
            return Err("Сначала подтвердите нестандартное подключение.".into());
        }
        let client = self.client.as_ref().map_err(Clone::clone)?.clone();
        self.cancel_catalog();
        self.sequence = self.sequence.wrapping_add(1);
        let generation = self.sequence;
        let flag = Arc::new(AtomicBool::new(false));
        self.catalog = Some((generation, flag.clone()));
        let tx = self.channel.clone();
        let wake = self.wake.clone();
        thread::spawn(move || {
            let answer = client.list_models_cancelable(&model, &flag);
            if tx.send(Update::Models(generation, id, answer)).is_ok() {
                wake();
            }
        });
        Ok(())
    }

    pub fn poll(&mut self) -> Vec<Event> {
        let mut dirty = false;
        let mut events = Vec::new();
        while let Ok(update) = self.receiver.try_recv() {
            match update {
                Update::Delta(id, chunk) if self.request.as_ref().is_some_and(|r| r.0 == id) => {
                    self.translation.push_str(&chunk);
                    dirty = true;
                }
                Update::Result(id, result, duration)
                    if self.request.as_ref().is_some_and(|r| r.0 == id) =>
                {
                    self.request = None;
                    match result {
                        Ok(text) => {
                            self.translation = text;
                            self.set_status(
                                format!("Перевод готов · {:.1} с", duration.as_secs_f32()),
                                false,
                            );
                        }
                        Err(e) => self.set_status(e, true),
                    }
                    dirty = true;
                }
                Update::Models(generation, id, response)
                    if self.catalog.as_ref().is_some_and(|r| r.0 == generation) =>
                {
                    self.catalog = None;
                    events.push(Event::Models(id, response));
                }
                _ => {}
            }
        }
        if dirty {
            events.push(Event::Changed);
        }
        events
    }

    pub fn save(
        &mut self,
        mut settings: Settings,
        env: &BTreeMap<String, String>,
    ) -> Result<(), String> {
        settings.normalize();
        let old = std::mem::replace(&mut self.config.settings, settings);
        if !self.demo {
            if let Err(e) = self.config.save_with_envs(env) {
                self.config.settings = old;
                return Err(e);
            }
        }
        self.allowed_connections.clear();
        self.set_status(
            if self.demo {
                "Настройки меняются только в демо."
            } else {
                "Настройки сохранены."
            },
            false,
        );
        Ok(())
    }

    pub fn save_selection(&mut self) -> Result<(), String> {
        if self.demo {
            Ok(())
        } else {
            self.config.save()
        }
    }

    pub fn import(&mut self, file: &Path) -> Result<(), String> {
        if self.demo {
            return Err("Импорт отключён в демо.".into());
        }
        let old = self.config.clone();
        if let Err(e) = self.config.import(file).and_then(|()| self.config.save()) {
            self.config = old;
            return Err(e);
        }
        self.allowed_connections.clear();
        self.set_status("Профиль импортирован.", false);
        Ok(())
    }

    pub fn export(&self, file: &Path) -> Result<(), String> {
        if self.demo {
            Err("Экспорт отключён в демо.".into())
        } else {
            self.config.export(file)
        }
    }
}

impl Drop for Controller {
    fn drop(&mut self) {
        self.cancel();
        self.cancel_catalog();
    }
}

/// The lock is per profile. It remains compatible with 0.1: launching again
/// raises the first instance without opening the same profile a second time.
pub struct Instance {
    _lock: File,
    wake: PathBuf,
    last: String,
}

impl Instance {
    pub fn acquire(profile: &Path) -> std::io::Result<Option<Self>> {
        let wake = profile.with_extension("wake");
        let lock = profile.with_extension("lock");
        if let Some(dir) = lock.parent().filter(|p| !p.as_os_str().is_empty()) {
            let mut builder = fs::DirBuilder::new();
            builder.recursive(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            builder.create(dir)?;
        }
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let lock = options.open(lock)?;
        match fs2::FileExt::try_lock_exclusive(&lock) {
            Ok(()) => {
                let last = fs::read_to_string(&wake).unwrap_or_default();
                Ok(Some(Self {
                    _lock: lock,
                    wake,
                    last,
                }))
            }
            Err(e)
                if e.kind() == std::io::ErrorKind::WouldBlock || e.raw_os_error() == Some(33) =>
            {
                let stamp = SystemTime::now()
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .unwrap_or_default();
                fs::write(wake, format!("{}-{}", std::process::id(), stamp.as_nanos()))?;
                Ok(None)
            }
            Err(e) => Err(e),
        }
    }

    pub fn take_raise(&mut self) -> bool {
        let current = fs::read_to_string(&self.wake).unwrap_or_default();
        if current == self.last {
            false
        } else {
            self.last = current;
            true
        }
    }
}

#[cfg(test)]
mod controller_tests {
    use super::*;

    #[test]
    fn demo_never_uses_live_catalog_or_creates_config() {
        let mut c = Controller::load(true).unwrap();
        let path = c.config.settings_path.clone();
        assert!(c.list_models(7, llm::Model::default()).is_err());
        assert!(c.export(&path).is_err());
        c.start().unwrap();
        let start = Instant::now();
        while c.is_busy() && start.elapsed() < Duration::from_secs(2) {
            c.poll();
            thread::sleep(Duration::from_millis(15));
        }
        assert_eq!(c.translation, EXAMPLE_RU);
        assert!(!c.is_busy());
        assert!(!path.exists());
    }

    #[test]
    fn captures_text_without_an_implicit_request_and_drops_stale_updates() {
        let mut c = Controller::load(true).unwrap();
        c.start().unwrap();
        c.capture("Hello, қазақ тілінде 🚀".into());
        thread::sleep(Duration::from_millis(70));
        assert!(c.poll().is_empty());
        assert!(!c.is_busy());
        assert!(c.translation.is_empty());
        assert!(c.source.ends_with("🚀"));
    }

    #[test]
    fn instance_lock_raises_first_instance_without_reopening_profile() {
        let stamp = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let folder = std::env::temp_dir().join(format!(
            "translator-native-instance-{}-{stamp}",
            std::process::id()
        ));
        let path = folder.join("settings.json");
        let mut main = Instance::acquire(&path).unwrap().unwrap();
        assert!(!main.take_raise());
        assert!(Instance::acquire(&path).unwrap().is_none());
        assert!(main.take_raise());
        assert!(!main.take_raise());
        assert!(!path.exists());
        drop(main);
        assert!(Instance::acquire(&path).unwrap().is_some());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn stale_catalog_events_cannot_replace_a_reused_native_dialog_id() {
        let mut c = Controller::load(true).unwrap();
        c.catalog = Some((6, Arc::new(AtomicBool::new(false))));
        c.channel
            .send(Update::Models(5, 17, Err("старая ошибка".into())))
            .unwrap();
        c.channel
            .send(Update::Models(6, 17, Ok(Vec::new())))
            .unwrap();
        let result = c.poll();
        assert!(matches!(result.as_slice(), [Event::Models(17, Ok(_))]));
    }

    #[test]
    fn consent_applies_only_to_exact_endpoint_and_profile_session() {
        let mut c = Controller::load(true).unwrap();
        let mut m = llm::Model {
            provider: "Custom".into(),
            api_endpoint: "https://example.invalid/v1".into(),
            ..Default::default()
        };
        assert!(c.needs_consent(&m));
        c.approve(&m);
        assert!(!c.needs_consent(&m));
        m.api_endpoint = "https://example.invalid/other".into();
        assert!(c.needs_consent(&m));
        m.api_endpoint = "http://127.0.0.1:36542/v1".into();
        assert!(!c.needs_consent(&m));
        m.access_token = "fixture-only".into();
        assert!(c.needs_consent(&m));
    }
}
