//! All network tests use an ephemeral local HTTP server and synthetic keys.
use super::*;
use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::mpsc,
    thread,
    time::Instant,
};

const KEY: &str = "synthetic-test-secret";
const SOURCE: &str = "  Добрый день!\n{language} \u{1f426}  ";
const SYSTEM: &str = "Target language: English.\n\nTest English / {literal}";
const ANSWER: &str = "Good day!";
const OPENAI: &str = r#"{"choices":[{"message":{"content":"Good day!"}}]}"#;
const SSE: &str = concat!(
    ": heartbeat\r\n\r\n",
    "data:{\"choices\":[{\"delta\":{\"role\":\"assistant\",\"content\":\"Good\"}}]}\r\n\r\n",
    "data: {\"choices\":[{\"delta\":{\"content\":[{\"type\":\"text\",\"text\":\" day\"},{\"text\":\"!\"}]}}]}\n\n",
    "data: [DONE]\n\n"
);

struct Request {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: Value,
}

fn receive(socket: &mut TcpStream) -> Request {
    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut reader = BufReader::new(socket);
    let mut start = String::new();
    reader.read_line(&mut start).unwrap();
    let mut fields = start.split_whitespace();
    let method = fields.next().unwrap().to_string();
    let path = fields.next().unwrap().to_string();
    let mut headers = HashMap::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        if line.trim().is_empty() {
            break;
        }
        let (k, v) = line.split_once(':').unwrap();
        headers.insert(k.to_ascii_lowercase(), v.trim().to_string());
    }
    let size = headers
        .get("content-length")
        .map_or(0, |s| s.parse().unwrap());
    let mut body = vec![0; size];
    reader.read_exact(&mut body).unwrap();
    let body = if size == 0 {
        Value::Null
    } else {
        serde_json::from_slice(&body).unwrap()
    };
    Request {
        method,
        path,
        headers,
        body,
    }
}

struct Reply(u16, String);

fn ok(body: impl ToString) -> Reply {
    Reply(200, body.to_string())
}

fn model(provider: &str, endpoint: &str, streaming: bool) -> Model {
    Model {
        provider: provider.into(),
        model_name: "gpt-4o".into(),
        api_endpoint: endpoint.into(),
        access_token: KEY.into(),
        streaming,
        folder_id: "sample-folder".into(),
    }
}

fn fixture(
    provider: &str,
    path: &str,
    streaming: bool,
    replies: Vec<Reply>,
) -> (Model, thread::JoinHandle<Vec<Request>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}{path}", listener.local_addr().unwrap());
    let worker = thread::spawn(move || {
        let mut requests = Vec::new();
        listener.set_nonblocking(true).unwrap();
        for Reply(status, body) in replies {
            let started = Instant::now();
            let mut socket = loop {
                match listener.accept() {
                    Ok((socket, _)) => break socket,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        assert!(
                            started.elapsed() < Duration::from_secs(5),
                            "expected another request"
                        );
                        thread::sleep(Duration::from_millis(1));
                    }
                    Err(e) => panic!("{e}"),
                }
            };
            socket.set_nonblocking(false).unwrap();
            requests.push(receive(&mut socket));
            let mime = if body.contains("data:") {
                "text/event-stream"
            } else {
                "application/json"
            };
            let mut response = format!(
                "HTTP/1.1 {status} Fixture\r\nContent-Type: {mime}\r\nConnection: close\r\nTransfer-Encoding: chunked\r\n"
            ).into_bytes();
            if status == 307 {
                response.extend_from_slice(b"Location: /not-authorized\r\n");
            }
            response.extend_from_slice(b"\r\n");
            for part in body.as_bytes().chunks(7) {
                write!(&mut response, "{:x}\r\n", part.len()).unwrap();
                response.extend_from_slice(part);
                response.extend_from_slice(b"\r\n");
            }
            response.extend_from_slice(b"0\r\n\r\n");
            socket.write_all(&response).unwrap();
        }
        requests
    });
    (model(provider, &endpoint, streaming), worker)
}

fn translate(client: &Client, m: &Model) -> (String, Vec<String>) {
    let mut deltas = Vec::new();
    let result = client
        .translate(
            m,
            SOURCE,
            "English",
            "Test {language} / {literal}",
            |text| {
                deltas.push(text.to_owned());
                true
            },
        )
        .unwrap();
    (result, deltas)
}

#[test]
fn endpoints_and_model_debug_do_not_expose_secrets() {
    for url in [
        "https://one.test/v1?api-version=2025",
        "http://127.0.0.1:1234/v1",
        "http://[::1]:3010",
        "http://localhost:42",
    ] {
        validate_endpoint(url).unwrap();
    }
    for url in [
        "",
        "http://external.test/v1",
        "http://localhost.foo.test/v1",
        "http://127.0.0.1@other.test",
        "http://0.0.0.0",
        "file:///a",
        "https://name:secret@api.test",
        "https://api.test/key#frag",
        "https://api.test/v1?key=sensitive",
        "https://api.test/v1?X-Api-Key=sensitive",
        "https://api.test/v1?access_token=sensitive",
        "https://api.test/v1?%6b%65%79=sensitive",
    ] {
        assert!(validate_endpoint(url).is_err(), "{url}");
    }
    assert!(is_loopback("http://[::1]:3322"));
    assert!(!is_loopback("https://localhost.example"));
    let m = model("OpenAI", "https://private.test/path", true);
    let text = format!("{m:?}");
    for value in [KEY, "private.test", "sample-folder"] {
        assert!(!text.contains(value));
    }
    assert!(provider("not provider").is_err());
    for (name, _, _) in PROVIDERS {
        let m = model(name, "", true);
        if *name == "Custom" {
            assert!(Service::new(&m, Operation::Translate).is_err());
        } else {
            let service = Service::new(&m, Operation::Translate).unwrap();
            assert_eq!(service.url.scheme(), "https");
        }
    }
}

#[test]
fn same_openai_contract_for_full_or_base_url_and_literal_user_text() {
    let client = Client::new().unwrap();
    for path in ["/v1", "/v1/chat/completions/"] {
        let (m, server) = fixture("oPeNAi", path, false, vec![ok(OPENAI)]);
        let (text, deltas) = translate(&client, &m);
        assert_eq!(text, ANSWER);
        assert!(deltas.is_empty());
        let req = server.join().unwrap().remove(0);
        assert_eq!(req.method, "POST");
        assert_eq!(req.path, "/v1/chat/completions");
        assert_eq!(req.headers["authorization"], format!("Bearer {KEY}"));
        assert_eq!(
            req.body,
            json!({
                "model":"gpt-4o", "temperature":0.7,
                "messages":[{"role":"system","content":SYSTEM},{"role":"user","content":SOURCE}]
            })
        );
    }
    assert!(system_message("Русский", "  ").contains(DEFAULT_PROMPT));
    let mut reasoning = model("OpenAI", "", false);
    reasoning.model_name = "gpt-5.4-mini".into();
    assert!(Service::new(&reasoning, Operation::Translate)
        .unwrap()
        .payload(&[])
        .get("temperature")
        .is_none());
}

#[test]
fn openrouter_stream_keeps_first_role_text_and_authors_headers() {
    let (m, server) = fixture(
        "OpenRouter",
        "/api/v1/chat/completions",
        true,
        vec![ok(SSE)],
    );
    let (text, deltas) = translate(&Client::new().unwrap(), &m);
    assert_eq!(text, ANSWER);
    assert_eq!(deltas, ["Good", " day!"]);
    let req = server.join().unwrap().remove(0);
    assert_eq!(req.headers["http-referer"], "http://localhost");
    assert_eq!(req.headers["x-title"], "LLM Translator");
    assert_eq!(req.headers["authorization"], format!("Bearer {KEY}"));
    assert_eq!(req.body["stream"], true);
    assert!(req.body.get("temperature").is_none());
}

#[test]
fn compatible_aliases_regular_stream_catalog_and_authorization() {
    let client = Client::new().unwrap();
    let ids = [
        "Groq",
        "DeepSeek",
        "Mistral",
        "xAI",
        "Together",
        "Perplexity",
        "Cerebras",
        "Nebius",
        "Custom",
    ];
    let prefixes = ["Token ", "Api-Key ", "Basic ", "Bearer ", ""];
    for (i, name) in ids.into_iter().enumerate() {
        let (mut m, server) = fixture(
            name,
            "/gateway/v1/chat/completions?api-version=3",
            false,
            vec![
                ok(json!({"choices":[{"message":{"content":[{"text":"Good "},{"text":"day!"}]}}]})),
                ok(SSE),
                ok(json!({"data":[{"id":"c-1","name":"Model C"}]})),
            ],
        );
        let prefix = prefixes[i % prefixes.len()];
        m.access_token = format!("{prefix}{KEY}");
        assert_eq!(translate(&client, &m).0, ANSWER);
        m.streaming = true;
        let (text, deltas) = translate(&client, &m);
        assert_eq!(text, ANSWER);
        assert_eq!(deltas.concat(), ANSWER);
        let catalog = client.list_models(&m).unwrap();
        assert_eq!(catalog[0].model_name, "c-1");
        assert_eq!(catalog[0].name, "Model C");
        let requests = server.join().unwrap();
        for (idx, req) in requests.iter().enumerate() {
            let auth = if prefix.is_empty() { "Bearer " } else { prefix };
            assert_eq!(req.headers["authorization"], format!("{auth}{KEY}"));
            if idx == 2 {
                assert_eq!(req.method, "GET");
                assert_eq!(req.path, "/gateway/v1/models?api-version=3");
            } else {
                assert_eq!(req.body["temperature"], 0.3);
                assert_eq!(req.body["stream"], idx == 1);
                assert_eq!(req.path, "/gateway/v1/chat/completions?api-version=3");
            }
        }
    }
}

#[test]
fn local_custom_without_key_and_catalog_shapes() {
    let (mut m, server) = fixture(
        "Custom",
        "/bespoke",
        false,
        vec![
            ok(OPENAI),
            ok(
                json!({"models":[{"model_id":"second","model_name":"Second"},{"model_id":"first"}]}),
            ),
            ok(json!(["first",{"model_name":"second"},{"name":"third"}])),
        ],
    );
    m.access_token.clear();
    let client = Client::new().unwrap();
    assert_eq!(translate(&client, &m).0, ANSWER);
    let first = client.list_models(&m).unwrap();
    assert_eq!(first[0].model_name, "first");
    assert_eq!(first[1].name, "Second");
    assert_eq!(client.list_models(&m).unwrap().len(), 3);
    let requests = server.join().unwrap();
    assert_eq!(requests[0].path, "/bespoke");
    assert!(requests
        .iter()
        .all(|r| !r.headers.contains_key("authorization")));
    m.api_endpoint = "https://example.test".into();
    assert!(client.list_models(&m).is_err());
}

#[test]
fn anthropic_separates_system_keeps_history_and_hides_reasoning() {
    let sse = concat!(
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"private\"}}\n\n",
        "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"Good day!\"}}\n\n",
        "data: {\"type\":\"message_stop\"}\n\n"
    );
    let (mut m, server) = fixture(
        "Anthropic",
        "/v1/messages",
        false,
        vec![
            ok(
                json!({"content":[{"type":"thinking","thinking":"private"},{"type":"text","text":"Good "},{"text":"day!"}]}),
            ),
            ok(sse),
        ],
    );
    let client = Client::new().unwrap();
    let result = client
        .translate_messages(
            &m,
            &[
                Message {
                    role: Role::System,
                    content: "System",
                },
                Message {
                    role: Role::User,
                    content: "First",
                },
                Message {
                    role: Role::Assistant,
                    content: "Answer",
                },
                Message {
                    role: Role::User,
                    content: "Next",
                },
            ],
            &AtomicBool::new(false),
            |_| false,
        )
        .unwrap();
    assert_eq!(result, ANSWER);
    m.streaming = true;
    let (text, deltas) = translate(&client, &m);
    assert_eq!(text, ANSWER);
    assert_eq!(deltas, [ANSWER]);
    let requests = server.join().unwrap();
    let req = &requests[0];
    assert_eq!(req.path, "/v1/messages");
    assert_eq!(req.headers["x-api-key"], KEY);
    assert_eq!(req.headers["anthropic-version"], "2023-06-01");
    assert!(!req.headers.contains_key("authorization"));
    assert_eq!(req.body["system"], "System");
    assert_eq!(req.body["max_tokens"], 4000);
    assert_eq!(
        req.body["messages"][1],
        json!({"role":"assistant","content":"Answer"})
    );
    assert_eq!(req.body["messages"][2]["content"], "Next");
    assert_eq!(requests[1].body["stream"], true);
}

#[test]
fn gemini_prefixed_and_bare_ids_and_stream() {
    let body = json!({"candidates":[{"content":{"parts":[
        {"text":"private", "thought":true}, {"text":"Good "},{"text":"day!"}
    ]},"finishReason":"STOP"}]});
    let (mut m, server) = fixture(
        "Google",
        "/v1beta",
        false,
        vec![ok(&body), ok(format!("data: {body}\n\n"))],
    );
    let client = Client::new().unwrap();
    m.model_name = "models/gemini-2.5-flash".into();
    assert_eq!(translate(&client, &m).0, ANSWER);
    m.model_name = "gemini-2.5-flash".into();
    m.streaming = true;
    let (text, deltas) = translate(&client, &m);
    assert_eq!(text, ANSWER);
    assert_eq!(deltas, [ANSWER]);
    let requests = server.join().unwrap();
    assert_eq!(
        requests[0].path,
        "/v1beta/models/gemini-2.5-flash:generateContent"
    );
    assert_eq!(
        requests[1].path,
        "/v1beta/models/gemini-2.5-flash:streamGenerateContent?alt=sse"
    );
    assert_eq!(requests[0].headers["x-goog-api-key"], KEY);
    assert_eq!(
        requests[0].body["system_instruction"]["parts"][0]["text"],
        SYSTEM
    );
    assert_eq!(requests[0].body["contents"][0]["parts"][0]["text"], SOURCE);
    assert_eq!(requests[0].body["generationConfig"]["temperature"], 0.3);
}

#[test]
fn yandex_both_auth_modes_catalog_and_versioning() {
    let answer = json!({"result":{"alternatives":[{"message":{"text":"  Good day! "}}]}});
    let (mut m, server) = fixture(
        "Yandex",
        "/foundationModels/v1/completion",
        true,
        vec![ok(&answer), ok(&answer), ok(&answer)],
    );
    let client = Client::new().unwrap();
    for (name, prefix) in [
        ("yandexgpt", ""),
        ("yandexgpt/rc", "Bearer "),
        ("yandexgpt-lite/latest", "Api-Key "),
    ] {
        m.access_token = format!("{prefix}{KEY}");
        m.model_name = name.to_owned();
        let (text, deltas) = translate(&client, &m);
        assert_eq!(text, ANSWER);
        assert!(deltas.is_empty());
    }
    let reqs = server.join().unwrap();
    assert_eq!(reqs[0].headers["authorization"], format!("Api-Key {KEY}"));
    assert!(!reqs[0].headers.contains_key("x-folder-id"));
    assert_eq!(reqs[1].headers["authorization"], format!("Bearer {KEY}"));
    assert_eq!(reqs[1].headers["x-folder-id"], "sample-folder");
    assert_eq!(reqs[2].headers["authorization"], format!("Api-Key {KEY}"));
    for (req, id) in reqs
        .iter()
        .zip(["yandexgpt/latest", "yandexgpt/rc", "yandexgpt-lite/latest"])
    {
        assert_eq!(req.body["modelUri"], format!("gpt://sample-folder/{id}"));
        assert_eq!(
            req.body["messages"][0],
            json!({"role":"system","text":SYSTEM})
        );
        assert_eq!(
            req.body["messages"][1],
            json!({"role":"user","text":SOURCE})
        );
        assert_eq!(
            req.body["completionOptions"],
            json!({"stream":false,"temperature":0.6,"maxTokens":2000})
        );
    }
    m.folder_id.clear();
    assert!(Service::new(&m, Operation::Translate)
        .err()
        .unwrap()
        .contains("Folder ID"));
    m.access_token.clear();
    let catalog = client.list_models(&m).unwrap();
    assert_eq!(catalog.len(), 2);
    assert_eq!(catalog[0].model_name, "yandexgpt-lite");
    assert_eq!(catalog[1].model_name, "yandexgpt");
}

#[test]
fn catalogs_filtered_sorted_paginated_and_urls_encoded() {
    let client = Client::new().unwrap();
    let (m, server) = fixture(
        "OpenAI",
        "/v1/chat/completions",
        false,
        vec![ok(
            json!({"data":[{"id":"o3-mini"},{"id":"gpt-4o"},{"id":"gpt-4o"},{"id":"embedding"},{"id":"gpt-image-1"}]}),
        )],
    );
    let catalog = client.list_models(&m).unwrap();
    assert_eq!(catalog.len(), 2);
    assert_eq!(catalog[0].model_name, "gpt-4o");
    assert_eq!(catalog[1].model_name, "o3-mini");
    let req = server.join().unwrap().remove(0);
    assert_eq!(req.path, "/v1/models");
    assert_eq!(req.headers["authorization"], format!("Bearer {KEY}"));

    let (m, server) = fixture(
        "Google",
        "/v1beta",
        false,
        vec![
            ok(
                json!({"models":[{"name":"models/abc","supportedGenerationMethods":["generateContent"]},{"name":"models/embed","supportedGenerationMethods":["embedContent"]}],"nextPageToken":"abc /?+"}),
            ),
            ok(
                json!({"models":[{"name":"models/xyz","supportedGenerationMethods":["countTokens","generateContent"]}]}),
            ),
        ],
    );
    let catalog = client.list_models(&m).unwrap();
    assert_eq!(catalog.len(), 2);
    assert_eq!(catalog[1].model_name, "models/xyz");
    let reqs = server.join().unwrap();
    assert_eq!(reqs[0].path, "/v1beta/models");
    assert_eq!(reqs[1].path, "/v1beta/models?pageToken=abc+%2F%3F%2B");
    assert_eq!(reqs[1].headers["x-goog-api-key"], KEY);

    let (m, server) = fixture(
        "Anthropic",
        "/v1/messages",
        false,
        vec![
            ok(
                json!({"data":[{"id":"foo","display_name":"Foo!"}],"has_more":true,"last_id":"foo"}),
            ),
            ok(json!({"data":[{"name":"abc","description":"Hello"}],"has_more":false})),
        ],
    );
    let catalog = client.list_models(&m).unwrap();
    assert_eq!(catalog.len(), 2);
    assert_eq!(catalog[0].description, "Hello");
    assert_eq!(catalog[1].name, "Anthropic - Foo!");
    let reqs = server.join().unwrap();
    assert_eq!(reqs[0].path, "/v1/models");
    assert_eq!(reqs[1].path, "/v1/models?after_id=foo");
    assert_eq!(reqs[1].headers["x-api-key"], KEY);

    let (m, server) = fixture(
        "OpenRouter",
        "/api/v1/chat/completions",
        false,
        vec![ok(json!({"data":[{"id":"org/name","name":"Org: Name"}]}))],
    );
    assert_eq!(
        client.list_models(&m).unwrap()[0].name,
        "OpenRouter - Org: Name"
    );
    let req = server.join().unwrap().remove(0);
    assert_eq!(req.path, "/api/v1/models");
}

#[test]
fn catalogs_detect_repeated_pages_and_failures() {
    let page = json!({"models":[],"nextPageToken":"abc"});
    let (m, server) = fixture("Google", "/v1beta", false, vec![ok(&page), ok(&page)]);
    let client = Client::new().unwrap();
    assert!(client.list_models(&m).unwrap_err().contains("повторил"));
    assert_eq!(server.join().unwrap().len(), 2);
    let (m, server) = fixture(
        "OpenAI",
        "/v1",
        false,
        vec![
            Reply(401, KEY.into()),
            ok(json!({"error":{"code":"model_not_found","message":KEY}})),
            ok("not JSON"),
            ok(json!({"unexpected":KEY})),
        ],
    );
    for _ in 0..4 {
        assert!(!client.list_models(&m).unwrap_err().contains(KEY));
    }
    assert_eq!(server.join().unwrap().len(), 4);
}

#[test]
fn fragmented_utf8_sse_preserves_multiline_data_and_final_delta() {
    let bytes = concat!(
        "\u{feff}: ping\r\n\r\n",
        "event: message\ndata: {\"choices\":\ndata: [{\"delta\":{\"content\":\"Привет 🐦\"}}]}\n\n",
        "data: {\"choices\":[{\"delta\":{\"content\":\"!\"},\"finish_reason\":\"stop\"}]}\n"
    )
    .as_bytes();
    let mut decoder = Events::default();
    let mut deltas = Vec::new();
    let mut end = false;
    for byte in bytes {
        end = decoder
            .feed(Wire::OpenAi, &[*byte], &mut |value| {
                deltas.push(value.to_owned());
                true
            })
            .unwrap();
    }
    assert!(end);
    assert_eq!(deltas, ["Привет 🐦", "!"]);
    assert_eq!(decoder.text, "Привет 🐦!");
}

#[test]
fn fallback_regular_json_and_no_final_newline_in_sse() {
    let (m, server) = fixture(
        "OpenAI",
        "/v1",
        true,
        vec![
            ok(OPENAI),
            ok(format!(
                "  \n{}\n",
                serde_json::to_string_pretty(&serde_json::from_str::<Value>(OPENAI).unwrap())
                    .unwrap()
            )),
            ok(SSE.trim_end()),
        ],
    );
    let client = Client::new().unwrap();
    for _ in 0..2 {
        let (text, deltas) = translate(&client, &m);
        assert_eq!(text, ANSWER);
        assert!(deltas.is_empty());
    }
    assert_eq!(translate(&client, &m).1.concat(), ANSWER);
    assert_eq!(server.join().unwrap().len(), 3);
}

#[test]
fn errors_do_not_become_translations_or_reveal_server_echo() {
    let codes = [
        307, 400, 401, 402, 403, 404, 408, 413, 422, 429, 500, 503, 504,
    ];
    let (m, server) = fixture(
        "OpenAI",
        "/v1",
        true,
        codes
            .iter()
            .map(|&code| Reply(code, format!("{{\"error\":{{\"message\":\"{KEY}\"}}}}")))
            .collect(),
    );
    let client = Client::new().unwrap();
    for code in codes {
        let error = client
            .translate(&m, SOURCE, "English", "", |_| panic!())
            .unwrap_err();
        assert!(error.contains(&format!("HTTP {code}")), "{error}");
        assert!(!error.contains(KEY));
        assert!(!error.contains(SOURCE));
    }
    assert_eq!(server.join().unwrap().len(), codes.len());
    let (m, server) = fixture(
        "OpenAI",
        "/v1",
        true,
        vec![
            ok("data: {\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}\n\n"),
            ok("data: nonsense\n\n"),
            ok(format!("data: {{\"error\":{{\"message\":\"{KEY}\"}}}}\n\n")),
            ok("data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"length\"}]}\n\n"),
            ok("data: [DONE]\n\n"),
            ok(json!({"choices":[{"message":{"refusal":KEY}}]})),
            ok(json!({"error":{"code":"invalid_api_key","message":KEY}})),
        ],
    );
    let reasons = [
        INCOMPLETE,
        INVALID_BODY,
        "Провайдер вернул ошибку",
        TRUNCATED,
        "не вернул текст",
        BLOCKED,
        "ключ API",
    ];
    for reason in reasons {
        let error = client
            .translate(&m, SOURCE, "English", "", |_| true)
            .unwrap_err();
        assert!(error.contains(reason), "{error}");
        assert!(!error.contains(KEY));
    }
    assert_eq!(server.join().unwrap().len(), reasons.len());
}

#[test]
fn explicit_and_provider_specific_failure_signals() {
    for (wire, reply, reason) in [
        (
            Wire::Gemini,
            json!({"promptFeedback":{"blockReason":"SAFETY"}}),
            BLOCKED,
        ),
        (
            Wire::Gemini,
            json!({"candidates":[{"finishReason":"MAX_TOKENS"}]}),
            TRUNCATED,
        ),
        (
            Wire::Anthropic,
            json!({"stop_reason":"max_tokens"}),
            TRUNCATED,
        ),
        (
            Wire::Yandex,
            json!({"result":{"alternatives":[{"status":"ALTERNATIVE_STATUS_CONTENT_FILTER"}]}}),
            BLOCKED,
        ),
        (
            Wire::Compatible,
            json!({"choices":[{"finish_reason":"content_filter"}]}),
            BLOCKED,
        ),
    ] {
        assert_eq!(regular_answer(wire, &reply).unwrap_err(), reason);
    }
    assert!(check_size(MAX_BODY).is_ok());
    assert!(check_size(MAX_BODY + 1).is_err());
}

#[test]
fn callback_and_preflight_cancellation() {
    let client = Client::new().unwrap();
    let (m, server) = fixture("OpenAI", "/v1", true, vec![ok(SSE)]);
    let closed = AtomicBool::new(true);
    assert_eq!(
        client
            .translate_cancelable(&m, SOURCE, "English", "", &closed, |_| true)
            .unwrap_err(),
        CANCELLED
    );
    assert_eq!(
        client.list_models_cancelable(&m, &closed).unwrap_err(),
        CANCELLED
    );
    let mut count = 0;
    let error = client
        .translate(&m, SOURCE, "English", "", |_| {
            count += 1;
            false
        })
        .unwrap_err();
    assert_eq!(count, 1);
    assert_eq!(error, CANCELLED);
    assert_eq!(server.join().unwrap().len(), 1);
}

#[test]
fn cancellation_aborts_waiting_for_headers_and_mid_stream() {
    let client = Client::new().unwrap();
    for stream in [false, true] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let m = model(
            "OpenAI",
            &format!("http://{}/v1", listener.local_addr().unwrap()),
            stream,
        );
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let worker_client = client.clone();
        let (tx, rx) = mpsc::channel();
        let worker = thread::spawn(move || {
            worker_client.translate_cancelable(&m, SOURCE, "English", "", &flag, |delta| {
                tx.send(delta.to_owned()).is_ok()
            })
        });
        let (mut socket, _) = listener.accept().unwrap();
        let _ = receive(&mut socket);
        if stream {
            socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: {\"choices\":[{\"delta\":{\"content\":\"first\"}}]}\n\n").unwrap();
            assert_eq!(rx.recv_timeout(Duration::from_secs(3)).unwrap(), "first");
        }
        // Server deliberately never sends the rest of this response.
        let start = Instant::now();
        cancel.store(true, Ordering::Relaxed);
        let mut byte = [0];
        let disconnected = socket.read(&mut byte);
        assert!(
            matches!(disconnected, Ok(0))
                || disconnected.is_err_and(|e| matches!(
                    e.kind(),
                    std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted
                ))
        );
        assert_eq!(worker.join().unwrap().unwrap_err(), CANCELLED);
        assert!(start.elapsed() < Duration::from_secs(3));
    }
}

#[test]
fn one_http_connection_can_serve_catalog_then_translation_without_shared_auth() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut model = model(
        "OpenAI",
        &format!("http://{}/v1", listener.local_addr().unwrap()),
        false,
    );
    let worker = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let first = receive(&mut socket);
        let body = r#"{"data":[{"id":"gpt-4o"}]}"#;
        write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n{body}",body.len()).unwrap();
        let second = receive(&mut socket);
        write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{OPENAI}",OPENAI.len()).unwrap();
        (first, second)
    });
    let client = Client::new().unwrap();
    assert_eq!(client.list_models(&model).unwrap()[0].model_name, "gpt-4o");
    model.access_token = "synthetic-second".into();
    assert_eq!(translate(&client.clone(), &model).0, ANSWER);
    let (first, second) = worker.join().unwrap();
    assert_eq!(first.headers["authorization"], format!("Bearer {KEY}"));
    assert_eq!(second.headers["authorization"], "Bearer synthetic-second");
}
