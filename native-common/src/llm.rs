//! Reusable transport for the translator. Run the synchronous entry points from
//! a UI worker, not the GUI event loop. A cancelled operation drops its HTTP
//! future, including when no response headers / tokens have arrived yet.

use reqwest::{
    header::{HeaderValue, ACCEPT, AUTHORIZATION},
    redirect::Policy,
    RequestBuilder, Response, Url,
};
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    fmt,
    future::Future,
    net::IpAddr,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::runtime::Runtime;

const DEFAULT_PROMPT: &str =
    "Переведи следующий текст на указанный язык, сохраняя стиль и тон оригинала.";
const CANCELLED: &str = "Отменено";
const MAX_BODY: usize = 32 * 1024 * 1024;
const MAX_PAGES: usize = 64;
const INVALID_BODY: &str = "Не удалось разобрать ответ провайдера.";
const INCOMPLETE: &str = "Ответ оборвался до завершения перевода. Попробуйте ещё раз.";
const BLOCKED: &str = "Провайдер отклонил текст или заблокировал ответ.";
const TRUNCATED: &str = "Модель достигла лимита ответа. Разделите текст на части.";

/// A resolved model for one request. Never persist this: it contains the key
/// itself, unlike settings.json, which only stores an environment variable name.
#[derive(Clone, Default)]
pub struct Model {
    pub provider: String,
    pub model_name: String,
    pub api_endpoint: String,
    pub access_token: String,
    pub folder_id: String,
    pub streaming: bool,
}

impl fmt::Debug for Model {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Model")
            .field("streaming", &self.streaming)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct ModelInfo {
    pub name: String,
    pub model_name: String,
    pub description: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wire {
    OpenAi,
    Router,
    Compatible,
    Anthropic,
    Gemini,
    Yandex,
}

// Known providers always have a safe HTTPS default. A user-defined Custom
// provider, by contrast, must explicitly name its endpoint.
const PROVIDERS: &[(&str, Wire, &str)] = &[
    ("OpenAI", Wire::OpenAi, "https://api.openai.com/v1"),
    (
        "Anthropic",
        Wire::Anthropic,
        "https://api.anthropic.com/v1/messages",
    ),
    (
        "Google",
        Wire::Gemini,
        "https://generativelanguage.googleapis.com/v1beta",
    ),
    (
        "OpenRouter",
        Wire::Router,
        "https://openrouter.ai/api/v1/chat/completions",
    ),
    (
        "Groq",
        Wire::Compatible,
        "https://api.groq.com/openai/v1/chat/completions",
    ),
    (
        "DeepSeek",
        Wire::Compatible,
        "https://api.deepseek.com/v1/chat/completions",
    ),
    (
        "Mistral",
        Wire::Compatible,
        "https://api.mistral.ai/v1/chat/completions",
    ),
    (
        "xAI",
        Wire::Compatible,
        "https://api.x.ai/v1/chat/completions",
    ),
    (
        "Together",
        Wire::Compatible,
        "https://api.together.xyz/v1/chat/completions",
    ),
    (
        "Perplexity",
        Wire::Compatible,
        "https://api.perplexity.ai/chat/completions",
    ),
    (
        "Cerebras",
        Wire::Compatible,
        "https://api.cerebras.ai/v1/chat/completions",
    ),
    (
        "Nebius",
        Wire::Compatible,
        "https://api.studio.nebius.ai/v1/chat/completions",
    ),
    (
        "Yandex",
        Wire::Yandex,
        "https://llm.api.cloud.yandex.net/foundationModels/v1/completion",
    ),
    ("Custom", Wire::Compatible, ""),
];

fn provider(name: &str) -> Result<(&'static str, Wire, &'static str), String> {
    PROVIDERS
        .iter()
        .copied()
        .find(|(id, _, _)| name.trim().eq_ignore_ascii_case(id))
        .ok_or_else(|| "Неизвестный провайдер. Проверьте настройки модели.".to_owned())
}

fn loopback_url(url: &Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    host.eq_ignore_ascii_case("localhost")
        || host
            .trim_matches(['[', ']'])
            .parse::<IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

pub fn is_loopback(endpoint: &str) -> bool {
    parse_endpoint(endpoint).is_ok_and(|url| loopback_url(&url))
}

pub fn validate_endpoint(endpoint: &str) -> Result<(), String> {
    parse_endpoint(endpoint).map(|_| ())
}

fn parse_endpoint(endpoint: &str) -> Result<Url, String> {
    let bad_url = "Укажите полный адрес API, например https://example.org/v1.";
    let endpoint = endpoint.trim();
    if endpoint.chars().any(char::is_whitespace) || endpoint.contains('\\') {
        return Err(bad_url.into());
    }
    let url = Url::parse(endpoint).map_err(|_| bad_url)?;
    if !url.has_host() || url.fragment().is_some() || !endpoint.contains("://") {
        return Err(bad_url.into());
    }
    if !(url.scheme() == "https" || url.scheme() == "http" && loopback_url(&url)) {
        return Err(
            "Для внешнего API нужен HTTPS. HTTP разрешён только на этом компьютере.".into(),
        );
    }
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query_pairs().any(|(key, _)| {
            let key = key.to_ascii_lowercase().replace(['-', '_'], "");
            [
                "key",
                "token",
                "secret",
                "password",
                "auth",
                "authorization",
                "signature",
                "credential",
            ]
            .iter()
            .any(|suffix| key.ends_with(suffix))
        })
    {
        return Err(
            "Не размещайте ключ или пароль в адресе API. Используйте переменную окружения.".into(),
        );
    }
    Ok(url)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Operation {
    Translate,
    Catalog,
}

struct Service<'a> {
    name: &'static str,
    wire: Wire,
    model: &'a Model,
    url: Url,
    streaming: bool,
}

impl<'a> Service<'a> {
    fn new(model: &'a Model, operation: Operation) -> Result<Self, String> {
        let (name, wire, default) = provider(&model.provider)?;
        let endpoint = model.api_endpoint.trim();
        let mut url = parse_endpoint(if endpoint.is_empty() {
            default
        } else {
            endpoint
        })?;
        let catalog = operation == Operation::Catalog;
        let streaming = !catalog && model.streaming && wire != Wire::Yandex;
        let model_name = model.model_name.trim();
        if !catalog && wire != Wire::Yandex && model_name.is_empty() {
            return Err("Укажите идентификатор модели.".into());
        }
        if wire == Wire::Yandex && model.folder_id.trim().is_empty() {
            return Err("Для Yandex GPT требуется Folder ID.".into());
        }
        if model.access_token.trim().is_empty() && !(name == "Custom" && loopback_url(&url)) {
            return Err(format!(
                "Для {name} не найден ключ API. Проверьте переменную окружения или .env."
            ));
        }

        let path = url.path().trim_end_matches('/');
        let final_path = match wire {
            Wire::Gemini => {
                let base = path.strip_suffix("/models").unwrap_or(path);
                if catalog {
                    format!("{base}/models")
                } else {
                    let id = model_name.strip_prefix("models/").unwrap_or(model_name);
                    if matches!(id, "" | "." | "..")
                        || !id
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
                    {
                        return Err("Проверьте идентификатор модели Google.".into());
                    }
                    let method = if streaming {
                        "streamGenerateContent"
                    } else {
                        "generateContent"
                    };
                    format!("{base}/models/{id}:{method}")
                }
            }
            Wire::Anthropic => {
                let base = path.strip_suffix("/messages").unwrap_or(path);
                let base = if base.is_empty() { "/v1" } else { base };
                format!("{base}/{}", if catalog { "models" } else { "messages" })
            }
            Wire::Yandex => path.to_owned(),
            Wire::OpenAi | Wire::Router | Wire::Compatible => {
                let base = path.strip_suffix("/chat/completions").unwrap_or(path);
                if catalog {
                    format!("{base}/models")
                } else if wire == Wire::OpenAi || path.ends_with("/v1") {
                    format!("{base}/chat/completions")
                } else {
                    // Preserve custom deployments with a non-standard route.
                    path.to_owned()
                }
            }
        };
        url.set_path(&final_path);
        if wire == Wire::Gemini && streaming {
            url.query_pairs_mut().append_pair("alt", "sse");
        }
        Ok(Self {
            name,
            wire,
            model,
            url,
            streaming,
        })
    }

    fn authorize(&self, request: RequestBuilder) -> Result<RequestBuilder, String> {
        let token = self.model.access_token.trim();
        if token.is_empty() {
            return Ok(request); // Anonymous loopback Custom only, checked in new().
        }
        let secret = |s: &str| {
            let mut v = HeaderValue::from_str(s).map_err(|_| "Проверьте формат ключа API.")?;
            v.set_sensitive(true);
            Ok::<HeaderValue, String>(v)
        };
        let mut req = request;
        match self.wire {
            Wire::Anthropic => {
                req = req
                    .header("x-api-key", secret(token)?)
                    .header("anthropic-version", "2023-06-01");
            }
            Wire::Gemini => req = req.header("x-goog-api-key", secret(token)?),
            Wire::Yandex => {
                let authorization = if token.starts_with("Bearer ") {
                    req = req.header("x-folder-id", secret(self.model.folder_id.trim())?);
                    token.to_owned()
                } else if token.starts_with("Api-Key ") {
                    token.to_owned()
                } else {
                    format!("Api-Key {token}")
                };
                req = req.header(AUTHORIZATION, secret(&authorization)?);
            }
            Wire::OpenAi | Wire::Router | Wire::Compatible => {
                let authorization = if ["Bearer ", "Basic ", "Token ", "Api-Key "]
                    .iter()
                    .any(|prefix| token.starts_with(prefix))
                {
                    token.to_owned()
                } else {
                    format!("Bearer {token}")
                };
                req = req.header(AUTHORIZATION, secret(&authorization)?);
                if self.wire == Wire::Router {
                    req = req
                        .header("HTTP-Referer", "http://localhost")
                        .header("X-Title", "LLM Translator");
                }
            }
        }
        Ok(req)
    }

    fn payload(&self, messages: &[Message<'_>]) -> Value {
        let model = self.model.model_name.trim();
        let stream = self.streaming;
        let system = messages.iter().rev().find(|m| m.role == Role::System);
        let dialog = messages.iter().filter(|m| m.role != Role::System);
        match self.wire {
            Wire::Anthropic => {
                let dialog: Vec<_> = dialog.collect();
                let mut data =
                    json!({"model":model,"messages":dialog,"stream":stream,"max_tokens":4000});
                if let Some(msg) = system {
                    data["system"] = json!(msg.content);
                }
                data
            }
            Wire::Gemini => {
                let contents: Vec<_> = dialog
                    .map(|m| {
                        let role = if m.role == Role::Assistant {
                            "model"
                        } else {
                            "user"
                        };
                        json!({"role":role,"parts":[{"text":m.content}]})
                    })
                    .collect();
                let mut data = json!({"contents":contents,"generationConfig":{"temperature":0.3}});
                if let Some(msg) = system {
                    data["system_instruction"] = json!({"parts":[{"text":msg.content}]});
                }
                data
            }
            Wire::Yandex => {
                let model = if model.is_empty() {
                    "yandexgpt-lite"
                } else {
                    model
                };
                let version = if model.ends_with("/latest") || model.ends_with("/rc") {
                    ""
                } else {
                    "/latest"
                };
                let uri = format!("gpt://{}/{model}{version}", self.model.folder_id.trim());
                let ordered: Vec<_> = messages
                    .iter()
                    .filter(|m| m.role == Role::System)
                    .chain(dialog)
                    .filter(|m| !m.content.trim().is_empty())
                    .map(|m| json!({"role":m.role,"text":m.content}))
                    .collect();
                json!({
                    "modelUri":uri,
                    "completionOptions":{"stream":false,"temperature":0.6,"maxTokens":2000},
                    "messages":ordered
                })
            }
            Wire::OpenAi | Wire::Compatible | Wire::Router => {
                let mut data = json!({"model":model,"messages":messages});
                if stream || self.wire == Wire::Compatible {
                    data["stream"] = json!(stream);
                }
                // Reasoning models can reject a non-default temperature.
                let reasoning = ["o1", "o3", "o4", "gpt-5", "gpt-6"]
                    .iter()
                    .any(|prefix| model.starts_with(prefix));
                if self.wire == Wire::Compatible {
                    data["temperature"] = json!(0.3);
                } else if !(self.wire == Wire::Router && stream || reasoning) {
                    data["temperature"] = json!(0.7);
                }
                data
            }
        }
    }
}

#[derive(Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    System,
    User,
    Assistant,
}

#[derive(Clone, Copy, Serialize)]
pub struct Message<'a> {
    pub role: Role,
    pub content: &'a str,
}

fn system_message(language: &str, prompt: &str) -> String {
    let prompt = if prompt.trim().is_empty() {
        DEFAULT_PROMPT
    } else {
        prompt
    };
    // Only the documented token is substituted; preserve other braces in the
    // bundled prompts (for example JSON, quoted titles or literal examples).
    format!(
        "Target language: {language}.\n\n{}",
        prompt.replace("{language}", language)
    )
}

/// Cheap clones share one networking thread, DNS resolver and connection pool.
/// Use one instance for all providers; no credentials are stored as defaults.
#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    runtime: Arc<Runtime>,
    debug: bool,
}

impl Client {
    pub fn new() -> Result<Self, String> {
        let debug = std::env::var("LLM_DEBUG")
            .is_ok_and(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"))
            || std::env::args_os().any(|arg| arg == "--debug");
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("translator-http")
            .enable_all()
            .build()
            .map_err(|_| "Не удалось создать сетевой поток.")?;
        let http = reqwest::Client::builder()
            .user_agent(concat!("LLM-Translator/", env!("CARGO_PKG_VERSION")))
            .redirect(Policy::none()) // never forward API keys or user text
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(90))
            .timeout(Duration::from_secs(240))
            .pool_idle_timeout(Duration::from_secs(75))
            .pool_max_idle_per_host(2)
            .build()
            .map_err(|_| "Не удалось инициализировать HTTPS.")?;
        Ok(Self {
            http,
            runtime: Arc::new(runtime),
            debug,
        })
    }

    pub fn translate(
        &self,
        model: &Model,
        text: &str,
        target_lang: &str,
        prompt: &str,
        on_delta: impl FnMut(&str) -> bool,
    ) -> Result<String, String> {
        self.translate_cancelable(
            model,
            text,
            target_lang,
            prompt,
            &AtomicBool::new(false),
            on_delta,
        )
    }

    /// on_delta receives *new text only*. Return false to abort. Always apply
    /// the returned full result on success: a provider may ignore streaming.
    pub fn translate_cancelable(
        &self,
        model: &Model,
        text: &str,
        target_lang: &str,
        prompt: &str,
        cancel: &AtomicBool,
        on_delta: impl FnMut(&str) -> bool,
    ) -> Result<String, String> {
        let language = target_lang.trim();
        if text.trim().is_empty() {
            return Err("Введите текст для перевода.".into());
        }
        if language.is_empty() {
            return Err("Выберите язык перевода.".into());
        }
        let system = system_message(language, prompt);
        self.translate_messages(
            model,
            &[
                Message {
                    role: Role::System,
                    content: &system,
                },
                Message {
                    role: Role::User,
                    content: text,
                },
            ],
            cancel,
            on_delta,
        )
    }

    /// Provider-level equivalent of translating a pre-built message history.
    pub fn translate_messages(
        &self,
        model: &Model,
        messages: &[Message<'_>],
        cancel: &AtomicBool,
        mut on_delta: impl FnMut(&str) -> bool,
    ) -> Result<String, String> {
        if !messages
            .iter()
            .any(|m| m.role == Role::User && !m.content.trim().is_empty())
        {
            return Err("Нет текста для отправки.".into());
        }
        self.run(cancel, async {
            let service = Service::new(model, Operation::Translate)?;
            let req = self
                .http
                .post(service.url.clone())
                .json(&service.payload(messages));
            let response = self.send(&service, req, "POST").await?;
            if service.streaming {
                read_stream(response, service.wire, |s| {
                    !cancel.load(Ordering::Relaxed) && on_delta(s)
                })
                .await
            } else {
                regular_answer(service.wire, &read_json(response).await?)
            }
        })
        .map_err(|error| {
            if error == CANCELLED {
                error
            } else {
                format!("Ошибка перевода: {error}")
            }
        })
    }

    pub fn list_models(&self, model: &Model) -> Result<Vec<ModelInfo>, String> {
        self.list_models_cancelable(model, &AtomicBool::new(false))
    }

    pub fn list_models_cancelable(
        &self,
        model: &Model,
        cancel: &AtomicBool,
    ) -> Result<Vec<ModelInfo>, String> {
        self.run(cancel, async {
            if provider(&model.provider)?.1 == Wire::Yandex {
                return Ok(yandex_models());
            }
            let service = Service::new(model, Operation::Catalog)?;
            let mut url = service.url.clone();
            let mut models = Vec::new();
            let mut seen = HashSet::new();
            for _ in 0..MAX_PAGES {
                let req = self
                    .http
                    .get(url)
                    .header(ACCEPT, "application/json")
                    .timeout(Duration::from_secs(30));
                let response = self.send(&service, req, "GET").await?;
                let data = read_json(response).await?;
                let cursor = catalog_page(&service, &data, &mut models)?;
                let Some((key, cursor)) = cursor else {
                    models.sort_by(|a, b| a.model_name.cmp(&b.model_name));
                    models.dedup_by(|a, b| a.model_name == b.model_name);
                    return Ok(models);
                };
                if !seen.insert(cursor.to_owned()) {
                    return Err("Провайдер повторил страницу списка моделей.".into());
                }
                // Never follow a link supplied in a provider's JSON: only add
                // its opaque cursor to the original approved API URL.
                url = service.url.clone();
                url.query_pairs_mut().append_pair(key, cursor);
            }
            Err("Слишком много страниц списка моделей.".into())
        })
    }

    fn run<T>(
        &self,
        cancel: &AtomicBool,
        future: impl Future<Output = Result<T, String>>,
    ) -> Result<T, String> {
        self.runtime.block_on(async {
            // Poll a borrowed flag, rather than spawning detached tasks. Dropping
            // this pinned future aborts the request even on a stalled connection.
            let mut future = std::pin::pin!(future);
            while !cancel.load(Ordering::Relaxed) {
                if let Ok(result) =
                    tokio::time::timeout(Duration::from_millis(40), &mut future).await
                {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    return result;
                }
            }
            Err(CANCELLED.into())
        })
    }

    async fn send(
        &self,
        service: &Service<'_>,
        request: RequestBuilder,
        method: &str,
    ) -> Result<Response, String> {
        let request = service.authorize(request)?;
        let started = std::time::Instant::now();
        let response = request.send().await.map_err(network_error)?;
        let status = response.status();
        if self.debug {
            // Only fixed metadata, never raw URLs, headers, settings or bodies.
            eprintln!(
                "[HTTP] {} {method} status={} stream={} headers_ms={}",
                service.name,
                status.as_u16(),
                service.streaming,
                started.elapsed().as_millis()
            );
        }
        if !status.is_success() {
            return Err(http_error(service.name, status.as_u16()));
        }
        Ok(response)
    }
}

fn network_error(error: reqwest::Error) -> String {
    // reqwest errors may include a full URL and query string.
    if error.is_timeout() {
        "Время ожидания истекло. Проверьте соединение и попробуйте ещё раз."
    } else if error.is_connect() {
        "Нет соединения с API. Проверьте сеть, адрес и сертификат сервера."
    } else if error.is_builder() {
        "Не удалось сформировать запрос. Проверьте адрес API и ключ."
    } else {
        "Не удалось получить ответ API. Проверьте подключение."
    }
    .into()
}

fn http_error(name: &str, code: u16) -> String {
    let reason = match code {
        300..=399 => "Перенаправление заблокировано. Укажите конечный адрес API.",
        400 | 422 => "Проверьте модель, параметры запроса и размер текста.",
        401 => "Ключ API недействителен или истёк. Проверьте ключ в настройках.",
        402 => "Проверьте баланс и условия доступа к модели.",
        403 => "Доступ запрещён. Проверьте разрешения ключа и доступность модели.",
        404 | 405 => "Проверьте адрес API и идентификатор модели.",
        408 | 504 => "Сервер не ответил вовремя. Повторите попытку позже.",
        413 => "Запрос слишком большой. Разделите текст на части.",
        429 => "Превышена квота или частота запросов. Попробуйте позже.",
        500..=599 => "Ошибка сервера. Попробуйте позже.",
        _ => "Провайдер не принял запрос.",
    };
    format!("{name} (HTTP {code}): {reason}")
}

fn response_error(data: &Value) -> Result<(), String> {
    if !data["error"].is_null() || data["type"] == "error" || !data["error_message"].is_null() {
        // Do not echo error.message: it can contain the key or the source text.
        let code = data["error"]["code"]
            .as_str()
            .or_else(|| data["error"]["type"].as_str())
            .unwrap_or_default();
        let reason = match code {
            "invalid_api_key" | "authentication_error" | "UNAUTHENTICATED" => "Проверьте ключ API.",
            "context_length_exceeded" | "input_too_long" => {
                "Слишком длинный текст. Разделите его на части."
            }
            "rate_limit_error"
            | "rate_limit_exceeded"
            | "insufficient_quota"
            | "RESOURCE_EXHAUSTED" => "Превышена квота или частота запросов.",
            "model_not_found" | "NOT_FOUND" => "Модель не найдена. Обновите список моделей.",
            _ => "Провайдер вернул ошибку. Проверьте модель и настройки доступа.",
        };
        return Err(reason.into());
    }
    Ok(())
}

fn check_size(total: usize) -> Result<(), String> {
    if total > MAX_BODY {
        return Err("Ответ API превышает 32 МиБ.".into());
    }
    Ok(())
}

async fn read_json(mut response: Response) -> Result<Value, String> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(network_error)? {
        check_size(bytes.len() + chunk.len())?;
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| INVALID_BODY.into())
}

fn text_parts(parts: &Value) -> String {
    if let Some(text) = parts.as_str() {
        return text.to_owned();
    }
    parts
        .as_array()
        .into_iter()
        .flatten()
        .filter(|part| part["thought"] != true)
        .filter(|part| matches!(part["type"].as_str(), None | Some("text" | "output_text")))
        .filter_map(|part| part["text"].as_str().or_else(|| part.as_str()))
        .collect()
}

fn check_finish(reason: &Value) -> Result<bool, String> {
    match reason.as_str().unwrap_or("") {
        "" | "FINISH_REASON_UNSPECIFIED" => Ok(false),
        "length"
        | "max_tokens"
        | "MAX_TOKENS"
        | "ALTERNATIVE_STATUS_TRUNCATED"
        | "model_context_window_exceeded" => Err(TRUNCATED.into()),
        "content_filter"
        | "refusal"
        | "SAFETY"
        | "RECITATION"
        | "BLOCKLIST"
        | "PROHIBITED_CONTENT"
        | "SPII"
        | "ALTERNATIVE_STATUS_CONTENT_FILTER" => Err(BLOCKED.into()),
        "error" | "OTHER" | "MALFORMED_FUNCTION_CALL" | "ALTERNATIVE_STATUS_PARTIAL" => {
            Err(INCOMPLETE.into())
        }
        _ => Ok(true),
    }
}

/// Plain and streaming responses share safety/error filters. Control events,
/// internal reasoning and tool arguments are never emitted as translations.
fn extract(wire: Wire, data: &Value, stream: bool) -> Result<(String, bool), String> {
    response_error(data)?;
    match wire {
        Wire::Yandex => {
            let alt = &data["result"]["alternatives"][0];
            check_finish(&alt["status"])?;
            Ok((text_parts(&alt["message"]["text"]), true))
        }
        Wire::Anthropic if stream => match data["type"].as_str() {
            Some("content_block_start") if data["content_block"]["type"] == "text" => {
                Ok((text_parts(&data["content_block"]["text"]), false))
            }
            Some("content_block_delta") if data["delta"]["type"] == "text_delta" => {
                Ok((text_parts(&data["delta"]["text"]), false))
            }
            Some("message_delta") => {
                Ok((String::new(), check_finish(&data["delta"]["stop_reason"])?))
            }
            Some("message_stop") => Ok((String::new(), true)),
            _ => Ok((String::new(), false)),
        },
        Wire::Anthropic => {
            check_finish(&data["stop_reason"])?;
            Ok((text_parts(&data["content"]), true))
        }
        Wire::Gemini => {
            if !data["promptFeedback"]["blockReason"].is_null() {
                return Err(BLOCKED.into());
            }
            let mut text = String::new();
            let mut finished = false;
            for candidate in data["candidates"].as_array().into_iter().flatten() {
                finished |= check_finish(&candidate["finishReason"])?;
                text.push_str(&text_parts(&candidate["content"]["parts"]));
            }
            Ok((text, finished))
        }
        Wire::OpenAi | Wire::Compatible | Wire::Router => {
            let first = &data["choices"][0];
            response_error(first)?;
            let finished = check_finish(&first["finish_reason"])?;
            let message = if stream && !first["delta"].is_null() {
                &first["delta"]
            } else {
                &first["message"]
            };
            if message["refusal"].as_str().is_some_and(|s| !s.is_empty()) {
                return Err(BLOCKED.into());
            }
            Ok((text_parts(&message["content"]), finished))
        }
    }
}

fn nonempty(answer: String) -> Result<String, String> {
    if answer.trim().is_empty() {
        Err("Провайдер не вернул текст перевода. Проверьте выбранную модель.".into())
    } else {
        Ok(answer)
    }
}

fn regular_answer(wire: Wire, data: &Value) -> Result<String, String> {
    let (text, _) = extract(wire, data, false)?;
    if matches!(wire, Wire::OpenAi | Wire::Router | Wire::Yandex) {
        nonempty(text.trim().to_owned())
    } else {
        nonempty(text)
    }
}

#[derive(Default)]
struct Events {
    line: Vec<u8>,
    data: Vec<u8>,
    text: String,
    json_fallback: bool,
    seen_sse: bool,
}

impl Events {
    /// Accumulate complete lines *as bytes* to survive splits inside Unicode
    /// code points. An ordinary JSON response is allowed even if we requested
    /// SSE (some local OpenAI-compatible gateways ignore the stream option).
    fn feed(
        &mut self,
        wire: Wire,
        bytes: &[u8],
        on_delta: &mut impl FnMut(&str) -> bool,
    ) -> Result<bool, String> {
        for piece in bytes.split_inclusive(|&b| b == b'\n') {
            self.line.extend_from_slice(piece);
            if !self.line.ends_with(b"\n") || self.json_fallback {
                continue;
            }
            let line = std::str::from_utf8(&self.line)
                .map_err(|_| INVALID_BODY)?
                .trim_start_matches('\u{feff}')
                .trim();
            if !self.seen_sse && line.starts_with('{') {
                self.json_fallback = true;
                continue;
            }
            if let Some(value) = line.strip_prefix("data:") {
                self.seen_sse = true;
                let value = value.trim_start();
                if value == "[DONE]" {
                    if !self.data.is_empty() {
                        return Err(INCOMPLETE.into());
                    }
                    return Ok(true);
                }
                if !self.data.is_empty() {
                    self.data.push(b'\n');
                }
                self.data.extend_from_slice(value.as_bytes());
                if !self.data.is_empty() {
                    // Support both line-per-event and multi-line SSE data fields.
                    match serde_json::from_slice(&self.data) {
                        Ok(packet) => {
                            self.data.clear();
                            let (delta, done) = extract(wire, &packet, true)?;
                            if !delta.is_empty() {
                                if !on_delta(&delta) {
                                    return Err(CANCELLED.into());
                                }
                                self.text.push_str(&delta);
                            }
                            if done {
                                return Ok(true);
                            }
                        }
                        Err(e) if e.is_eof() => {}
                        Err(_) => return Err(INVALID_BODY.into()),
                    }
                }
            } else if line.is_empty() && !self.data.is_empty() {
                return Err(INCOMPLETE.into());
            }
            self.line.clear();
        }
        Ok(false)
    }
}

async fn read_stream(
    mut response: Response,
    wire: Wire,
    mut on_delta: impl FnMut(&str) -> bool,
) -> Result<String, String> {
    let mut events = Events::default();
    let mut count = 0;
    while let Some(chunk) = response.chunk().await.map_err(network_error)? {
        count += chunk.len();
        check_size(count)?;
        if events.feed(wire, &chunk, &mut on_delta)? {
            return nonempty(events.text);
        }
    }
    if events.feed(wire, b"\n", &mut on_delta)? {
        return nonempty(events.text);
    }
    if events.json_fallback {
        let body = serde_json::from_slice(&events.line).map_err(|_| INVALID_BODY)?;
        return regular_answer(wire, &body);
    }
    Err(INCOMPLETE.into())
}

fn yandex_models() -> Vec<ModelInfo> {
    [
        (
            "Yandex GPT Lite",
            "yandexgpt-lite",
            "Быстрая модель Yandex GPT с базовыми возможностями",
        ),
        (
            "Yandex GPT",
            "yandexgpt",
            "Полная модель Yandex GPT с расширенными возможностями",
        ),
    ]
    .into_iter()
    .map(|(name, id, description)| ModelInfo {
        name: name.into(),
        model_name: id.into(),
        description: description.into(),
    })
    .collect()
}

fn model_field<'a>(item: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|key| item[*key].as_str().map(str::trim).filter(|s| !s.is_empty()))
}

fn openai_chat(id: &str) -> bool {
    ["gpt-", "chatgpt-", "o1", "o3", "o4", "text-davinci-", "ft:"]
        .iter()
        .any(|prefix| id.starts_with(prefix))
        && !["gpt-image-", "-transcribe", "-tts", "-realtime", "-audio-"]
            .iter()
            .any(|fragment| id.contains(fragment))
}

fn catalog_page<'a>(
    service: &Service<'_>,
    data: &'a Value,
    out: &mut Vec<ModelInfo>,
) -> Result<Option<(&'static str, &'a str)>, String> {
    response_error(data)?;
    let items = data["data"]
        .as_array()
        .or_else(|| data["models"].as_array())
        .or_else(|| data.as_array())
        .ok_or("Неизвестный формат списка моделей.")?;
    for item in items {
        let id = match service.wire {
            Wire::Gemini => model_field(item, &["name", "id"]),
            _ => model_field(item, &["id", "model_id", "model_name", "name"])
                .or_else(|| item.as_str().map(str::trim)),
        };
        let Some(id) = id.filter(|s| !s.is_empty()) else {
            continue;
        };
        if service.wire == Wire::OpenAi && !openai_chat(id) {
            continue;
        }
        if service.wire == Wire::Gemini
            && !item["supportedGenerationMethods"]
                .as_array()
                .is_some_and(|methods| methods.iter().any(|m| m == "generateContent"))
        {
            continue;
        }
        let display =
            model_field(item, &["display_name", "displayName", "name", "model_name"]).unwrap_or(id);
        let name = if service.wire == Wire::Compatible {
            display.to_owned()
        } else {
            format!("{} - {display}", service.name)
        };
        let description = model_field(item, &["description"])
            .map(str::to_owned)
            .unwrap_or_else(|| format!("{} {display}", service.name));
        out.push(ModelInfo {
            name,
            model_name: id.to_owned(),
            description,
        });
    }
    match service.wire {
        Wire::Gemini => Ok(model_field(data, &["nextPageToken"]).map(|token| ("pageToken", token))),
        Wire::Anthropic if data["has_more"] == true => {
            let id = model_field(data, &["last_id"])
                .or_else(|| items.last().and_then(|item| model_field(item, &["id"])))
                .ok_or("В ответе Anthropic нет идентификатора следующей страницы.")?;
            Ok(Some(("after_id", id)))
        }
        _ => Ok(None),
    }
}

#[cfg(test)]
#[path = "llm_tests.rs"]
mod tests;
