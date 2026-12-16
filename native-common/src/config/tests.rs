use super::*;

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static ID: AtomicUsize = AtomicUsize::new(0);
        let path = env::temp_dir().join(format!(
            "translator-config-{}-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn put(&self, name: &str, text: &str) {
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn load(&self, explicit: Option<&str>) -> Result<Config, String> {
        Config::from_dirs(
            explicit.map(|p| self.path(p)),
            &self.path("cwd"),
            &[self.path("bin")],
            &self.path("rust"),
            &self.path("legacy"),
        )
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn bundled_catalog_starts_visible_with_neutral_prompt() {
    let s = Settings::default();
    assert_eq!(s.providers.len(), 13);
    assert_eq!(s.models.available.len(), 30);
    assert_eq!(s.languages.available.len(), 8);
    assert_eq!(s.prompts.available.len(), 11);
    assert_eq!(s.current_prompt().unwrap().name, "Базовый");
    assert_eq!(s.current_model().unwrap().model_name, "gpt-5.4-mini");
    assert_eq!(s.languages.current, "Русский");
    assert!(!s.behavior.start_minimized);
    assert!(s.providers.keys().all(|p| !s.uses_custom_connection(p)));
    assert_eq!(Settings::from_json(BUNDLED).unwrap(), s);
}

#[test]
fn empty_and_partial_python_settings_are_not_new_installations() {
    let s = Settings::from_json("{}").unwrap();
    assert!(s.models.available.is_empty());
    assert!(s.current_model().is_none());
    assert_eq!(s.prompts.available.len(), 3);
    assert!(s.prompts.current.is_none());
    assert_eq!(s.languages.current, "English");
    assert_eq!(s.window.width, 800);
    assert_eq!(s.providers["DeepSeek"].access_token_env, "DEEPSEEK_API_KEY");
    let s = Settings::from_json(
        r#"{"window":{"x":-100},"font":{"size":"18"},"hotkey":{"key":""},
        "theme":{"mode":"dark"},"behavior":{"start_minimized":true}}"#,
    )
    .unwrap();
    assert_eq!((s.window.x, s.window.height), (-100, 600));
    assert_eq!(s.font.size, 18);
    assert!(s.hotkey.key.is_empty());
    assert!(s.behavior.start_minimized && s.behavior.minimize_to_tray_on_close);
    assert_eq!(s.theme.mode, "dark");
}

#[test]
fn migrates_string_model_name_and_endpoint_variants() {
    let s = Settings::from_json(
        r#"{
        "models":{"available":[
            {"provider":"OpenAI","model_name":"same","streaming":true},
            {"provider":"Groq","model_name":"same","name":"legacy-label"}],
            "current":"legacy-label"},
        "providers":{
            "OpenAI":{"api_endpoint":"https://api.openai.com/v1/chat/completions/"},
            "Groq":{"api_endpoint":"https://api.groq.com/openai/v1/"},
            "DeepSeek":{"api_endpoint":"https://local.invalid/v1/"},
            "xAI":{"api_endpoint":"https://api.x.ai/v1/chat/completions/"},
            "Cerebras":{"api_endpoint":null},
            "Yandex":{"folder_id":"folder-test"}
        }}"#,
    )
    .unwrap();
    assert_eq!(s.current_model().unwrap().provider, "Groq");
    assert!(!s.current_model().unwrap().streaming);
    assert_eq!(s.models.current, Some(s.models.available[1].key()));
    assert_eq!(
        s.providers["OpenAI"].api_endpoint,
        "https://api.openai.com/v1"
    );
    assert_eq!(
        s.providers["Groq"].api_endpoint,
        "https://api.groq.com/openai/v1/chat/completions"
    );
    assert_eq!(
        s.providers["DeepSeek"].api_endpoint,
        "https://local.invalid/v1/chat/completions"
    );
    assert_eq!(s.providers["Yandex"].folder_id, "folder-test");
    assert_eq!(s.providers["Cerebras"], catalog().providers["Cerebras"]);
    assert!(!s.uses_custom_connection("xAI"));
    assert!(s.uses_custom_connection("DeepSeek"));
    let second = Settings::from_json(&serde_json::to_string(&s).unwrap()).unwrap();
    assert_eq!(second, s);
}

#[test]
fn migrates_legacy_current_model_by_id_as_in_python() {
    let s = Settings::from_json(
        r#"{"models":{"available":[
        {"provider":"Groq","model_name":"first"},
        {"provider":"OpenAI","model_name":"gpt-4o-mini","streaming":true}],
        "current":"gpt-4o-mini"}}"#,
    )
    .unwrap();
    assert_eq!(s.models.current, Some(s.models.available[1].key()));
    assert!(s.current_model().unwrap().streaming);
}

#[test]
fn current_prompt_refreshes_from_catalog_and_empty_lists_remain_empty() {
    let mut s = Settings::from_json(
        r#"{
        "languages":{"available":["Русский"],"current":"old"},
        "prompts":{"available":[{"name":"Пример","text":"новый"}],
                   "current":{"name":"Пример","text":"старый"}},
        "system_prompt":"Переведи на {language}."}"#,
    )
    .unwrap();
    assert_eq!(s.current_prompt().unwrap().text, "новый");
    assert_eq!(s.languages.current, "Русский");
    s.languages.available.clear();
    s.prompts.available.clear();
    s.normalize();
    assert!(s.languages.current.is_empty());
    assert!(s.current_prompt().is_none());
    assert_eq!(s.system_prompt, "Переведи на {language}.");
}

#[test]
fn drop_legacy_inline_secrets_and_refuse_credentials_in_urls() {
    let s = Settings::from_json(r#"{
        "providers":{"OpenAI":{"access_token":"invalid-fixture","api_key":"invalid-fixture"}},
        "models":{"available":[{"provider":"OpenAI","model_name":"m","access_token":"invalid-fixture"}]},
        "access_token":"invalid-fixture"}"#).unwrap();
    let data = String::from_utf8(s.json_bytes().unwrap()).unwrap();
    assert!(!data.contains("invalid-fixture"));
    for bad in [
        r#"{"providers":{"OpenAI":{"api_endpoint":"https://invalid-fixture@example.org/v1"}}}"#,
        r#"{"providers":{"OpenAI":{"api_endpoint":"https://example.org/v1?api_key=invalid-fixture"}}}"#,
        r#"{"providers":{"OpenAI":{"access_token_env":"invalid-fixture"}}}"#,
        r#"{"models":{"available":"invalid-fixture"}}"#,
        r#"{"incorrect":"invalid-fixture"}"#,
        r#"{"models":"invalid-fixture""#,
    ] {
        assert!(!Settings::from_json(bad)
            .unwrap_err()
            .contains("invalid-fixture"));
    }
}

#[test]
fn recognizes_user_defined_endpoint_and_variable_names() {
    let mut s = Settings::default();
    s.providers.get_mut("OpenAI").unwrap().access_token_env = "PORT_TEST_ALT_NAME".into();
    assert!(s.uses_custom_connection("OpenAI"));
    assert!(s.uses_custom_connection("Other"));
    let cfg = Settings::from_json(
        r#"{"providers":{"Example":{"api_endpoint":"http://localhost:1234/v1"}}}"#,
    )
    .unwrap();
    assert_eq!(
        cfg.providers["Example"].api_endpoint,
        "http://localhost:1234/v1"
    );
}

#[test]
fn migration_uses_application_before_cwd_then_persists_separately() {
    let t = Fixture::new();
    t.put("bin/settings.json", r#"{"font":{"size":17}}"#);
    t.put("cwd/settings.json", r#"{"font":{"size":18}}"#);
    t.put("legacy/settings.json", r#"{"font":{"size":19}}"#);
    let mut c = t.load(None).unwrap();
    assert_eq!(c.imported_from, Some(t.path("bin/settings.json")));
    assert_eq!(c.settings.font.size, 17);
    assert_eq!(c.settings_path, t.path("rust/settings.json"));
    assert!(!c.settings_path.exists());
    c.settings.font.size = 22;
    c.save().unwrap();
    let after = t.load(None).unwrap();
    assert_eq!(after.settings.font.size, 22);
    assert_eq!(after.imported_from, None);
    assert_eq!(
        read_text(&t.path("bin/settings.json")).unwrap(),
        r#"{"font":{"size":17}}"#
    );
    let explicit = t.load(Some("legacy/settings.json")).unwrap();
    assert_eq!(explicit.settings.font.size, 19);
    assert_eq!(explicit.settings_path, t.path("legacy/settings.json"));
    assert!(explicit.imported_from.is_none());
}

#[test]
fn import_export_isolated_from_adjacent_env_and_invalid_import() {
    let t = Fixture::new();
    t.put("outside/settings.json", r#"{"font":{"size":21}}"#);
    t.put("outside/.env", "PORT_TEST_IMPORTED_6842=invalid-fixture\n");
    t.put("outside/broken.json", "{");
    let mut c = t.load(None).unwrap();
    c.import(&t.path("outside/settings.json")).unwrap();
    assert_eq!(c.env_value("PORT_TEST_IMPORTED_6842"), "");
    assert!(c.export(&t.path("outside/settings.json")).is_err());
    assert!(c.export(&t.path("outside/.env")).is_err());
    assert!(c.import(&t.path("outside/broken.json")).is_err());
    assert_eq!(c.settings.font.size, 21);
    assert!(!c.settings_path.exists());
    c.export(&t.path("exchange.json")).unwrap();
    let parsed = Settings::from_json(&read_text(&t.path("exchange.json")).unwrap()).unwrap();
    assert_eq!(parsed, c.settings);
}

#[test]
fn env_precedence_first_file_first_assignment_session_override() {
    let t = Fixture::new();
    t.put(
        "cwd/.env",
        "PORT_TEST_PRIMARY=cwd\nPORT_TEST_PRIMARY=duplicate\n",
    );
    t.put(
        "bin/.env",
        "PORT_TEST_PRIMARY=bin\nPORT_TEST_SECONDARY=bin\n",
    );
    t.put(
        "rust/.env",
        "PORT_TEST_PRIMARY=rust\nPORT_TEST_TERTIARY=rust\n",
    );
    t.put(
        "rust/settings.json",
        r#"{"providers":{"OpenAI":{"access_token_env":"PORT_TEST_PRIMARY"}}}"#,
    );
    let mut c = t.load(None).unwrap();
    assert_eq!(c.env_path, t.path("cwd/.env"));
    assert_eq!(c.token("OpenAI"), "cwd");
    assert_eq!(c.env_value("PORT_TEST_SECONDARY"), "bin");
    assert_eq!(c.env_value("PORT_TEST_TERTIARY"), "rust");
    c.set_env("PORT_TEST_PRIMARY", "session").unwrap();
    assert_eq!(c.token("OpenAI"), "session");
    assert_eq!(
        read_text(&c.env_path).unwrap(),
        "PORT_TEST_PRIMARY=session\n"
    );
    assert_eq!(t.load(None).unwrap().token("OpenAI"), "session");
}

#[test]
fn process_precedence_and_demo_isolation() {
    // Spawn this test only, with synthetic process variables, avoiding any
    // unsound global env mutation in the multithreaded test runner.
    const KEY: &str = "PORT_TEST_PROCESS_CFG_9829";
    if env::var(KEY).as_deref() == Ok("synthetic-process") {
        let t = Fixture::new();
        t.put("cwd/.env", &format!("{KEY}=from-file\n"));
        let mut c = t.load(None).unwrap();
        assert_eq!(c.env_value(KEY), "synthetic-process");
        c.set_env(KEY, "new").unwrap();
        assert_eq!(c.env_value(KEY), "new");
        assert_eq!(t.load(None).unwrap().env_value(KEY), "synthetic-process");
        let mut demo = Config::temporary_demo().unwrap();
        assert!(demo.env_value(KEY).is_empty());
        assert!(demo.save().is_err());
        assert!(demo.set_env(KEY, "ignored").is_err());
        return;
    }
    let result = std::process::Command::new(env::current_exe().unwrap())
        .arg("process_precedence_and_demo_isolation")
        .env(KEY, "synthetic-process")
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stdout)
    );
    assert!(String::from_utf8_lossy(&result.stdout).contains("1 passed"));
}

#[test]
fn quoted_env_values_round_trip_preserving_unicode_lines_and_comments() {
    let t = Fixture::new();
    t.put("bin/.env", "\u{feff}# comment\r\nexport PORT_TEST_QUOTES=old\r\nPORT_TEST_QUOTES=duplicate\r\nOTHER=yes");
    let mut c = t.load(None).unwrap();
    let value = "Астана \"строка\" '1' # \\literal";
    c.set_envs(&BTreeMap::from([
        ("PORT_TEST_QUOTES".into(), value.into()),
        ("PORT_TEST_EMPTY".into(), String::new()),
        ("PORT_TEST_SPACES".into(), "a b # c".into()),
    ]))
    .unwrap();
    let text = read_text(&c.env_path).unwrap();
    assert_eq!(text.matches("PORT_TEST_QUOTES=").count(), 1);
    assert!(text.starts_with("\u{feff}# comment\r\nexport PORT_TEST_QUOTES="));
    assert!(text.contains("OTHER=yes\r\nPORT_TEST_EMPTY=\"\"\r\n"));
    assert!(text.contains("PORT_TEST_SPACES='a b # c'\r\n"));
    let reloaded = t.load(None).unwrap();
    assert_eq!(reloaded.env_value("PORT_TEST_QUOTES"), value);
    assert_eq!(reloaded.env_value("PORT_TEST_SPACES"), "a b # c");
    assert_eq!(parse_value("\"quoted #\" # comment"), "quoted #");
    assert_eq!(parse_value("bare#value # comment"), "bare#value");
    assert_eq!(parse_value("'no\\nescape'"), "no\\nescape");
    assert_eq!(parse_value("\"yes\\nescape\""), "yes\nescape");
}

#[test]
fn reject_invalid_keys_and_multiline_before_changing_anything() {
    let t = Fixture::new();
    t.put("cwd/.env", "PORT_TEST_BAD=old\n");
    let mut c = t.load(None).unwrap();
    for key in ["", "BAD KEY", "BAD.KEY", "0NOT_OK", "BAD=", "bad-name"] {
        assert!(c.set_env(key, "invalid-fixture").is_err());
    }
    for value in ["\n", "\r", "\0"] {
        assert!(c.set_env("PORT_TEST_BAD", value).is_err());
    }
    let values = BTreeMap::from([
        ("PORT_TEST_BAD".into(), "updated".into()),
        ("BAD KEY".into(), "ignored".into()),
    ]);
    assert!(c.save_with_envs(&values).is_err());
    assert!(!c.settings_path.exists());
    assert_eq!(read_text(&c.env_path).unwrap(), "PORT_TEST_BAD=old\n");
    assert_eq!(c.env_value("PORT_TEST_BAD"), "old");
}

#[test]
fn saving_settings_and_keys_keeps_them_in_separate_files() {
    let t = Fixture::new();
    let mut c = t.load(Some("portable/config.json")).unwrap();
    assert_eq!(c.env_path, t.path("portable/.env"));
    let values = BTreeMap::from([("PORT_TEST_ISOLATION".into(), "invalid-fixture".into())]);
    c.save_with_envs(&values).unwrap();
    assert!(!read_text(&c.settings_path)
        .unwrap()
        .contains("invalid-fixture"));
    assert_eq!(
        read_text(&c.env_path).unwrap(),
        "PORT_TEST_ISOLATION=invalid-fixture\n"
    );
    assert_eq!(fs::read_dir(t.path("portable")).unwrap().count(), 2);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for path in [&c.env_path, &c.settings_path] {
            assert_eq!(
                fs::metadata(path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        assert_eq!(
            fs::metadata(t.path("portable"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o700
        );
    }
}

#[test]
fn failed_env_commit_rolls_back_json_and_leaves_settings_inputs_intact() {
    let t = Fixture::new();
    t.put("rust/settings.json", r#"{"font":{"size":18}}"#);
    let mut c = t.load(None).unwrap();
    c.settings.font.size = 20;
    fs::create_dir(&c.env_path).unwrap(); // deterministic failed second write
    let values = BTreeMap::from([("PORT_TEST_ROLLBACK".into(), "invalid-fixture".into())]);
    assert!(c.save_with_envs(&values).is_err());
    assert_eq!(
        read_text(&c.settings_path).unwrap(),
        r#"{"font":{"size":18}}"#
    );
    assert_eq!(c.settings.font.size, 20);
    assert!(c.env_value("PORT_TEST_ROLLBACK").is_empty());
    assert_eq!(fs::read_dir(t.path("rust")).unwrap().count(), 2);
}

#[test]
fn malformed_existing_profile_is_never_silently_overwritten() {
    let t = Fixture::new();
    t.put("rust/settings.json", "{bad");
    assert!(t.load(None).is_err());
    assert_eq!(read_text(&t.path("rust/settings.json")).unwrap(), "{bad");
}

#[cfg(unix)]
#[test]
fn symlink_and_readonly_files_are_not_replaced() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let t = Fixture::new();
    t.put("rust/settings.json", "{}");
    t.put("outside/target", "PORT_TEST_SYMLINK=old");
    symlink(t.path("outside/target"), t.path("rust/.env")).unwrap();
    let mut c = t.load(None).unwrap();
    assert!(c.set_env("PORT_TEST_SYMLINK", "new").is_err());
    assert_eq!(
        read_text(&t.path("outside/target")).unwrap(),
        "PORT_TEST_SYMLINK=old"
    );
    assert!(c.env_path.is_symlink());
    fs::set_permissions(&c.settings_path, fs::Permissions::from_mode(0o400)).unwrap();
    assert!(c.save().is_err());
    assert_eq!(read_text(&c.settings_path).unwrap(), "{}");
}

#[test]
fn recovery_uses_only_its_own_files_without_clobbering_primary() {
    let t = Fixture::new();
    t.put("rust/settings.json", "{bad");
    t.put("rust/.env", "PORT_TEST_RECOVERY=from-primary\n");
    assert!(t.load(None).is_err());
    let mut c = Config::recovery_in(&t.path("rust")).unwrap();
    assert_eq!(
        c.settings_path,
        t.path("rust/Recovery/settings.recovered.json")
    );
    assert_eq!(c.env_path, t.path("rust/Recovery/.env"));
    assert!(c.env_value("PORT_TEST_RECOVERY").is_empty());
    c.settings.font.size = 23;
    c.save_with_envs(&BTreeMap::from([(
        "PORT_TEST_RECOVERY".into(),
        "new-fixture".into(),
    )]))
    .unwrap();
    let reloaded = Config::recovery_in(&t.path("rust")).unwrap();
    assert_eq!(reloaded.settings.font.size, 23);
    assert_eq!(reloaded.env_value("PORT_TEST_RECOVERY"), "new-fixture");
    assert_eq!(read_text(&t.path("rust/settings.json")).unwrap(), "{bad");
    assert_eq!(
        read_text(&t.path("rust/.env")).unwrap(),
        "PORT_TEST_RECOVERY=from-primary\n"
    );
}
