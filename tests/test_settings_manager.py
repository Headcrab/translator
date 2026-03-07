import os


class TestSettingsManager:
    def test_settings_manager_initialization_uses_isolated_path(
        self, isolated_settings
    ):
        """Инициализация использует явно заданный path к конфигу."""
        manager, settings_path = isolated_settings

        assert manager is not None
        assert os.path.abspath(manager.settings_file) == os.path.abspath(
            str(settings_path)
        )

    def test_get_hotkey_default(self, isolated_settings):
        """Возвращает дефолтный hotkey."""
        manager, _ = isolated_settings
        modifiers, key = manager.get_hotkey()

        assert isinstance(modifiers, list)
        assert isinstance(key, str)
        assert len(modifiers) > 0
        assert len(key) > 0

    def test_get_models(self, isolated_settings):
        """Пустой конфиг возвращает список моделей без падения."""
        manager, _ = isolated_settings
        models, current_model = manager.get_models()

        assert isinstance(models, list)
        assert current_model is None

    def test_model_management_uses_current_contract(
        self, isolated_settings, monkeypatch
    ):
        """Работа с моделями использует контракт provider/model_name."""
        manager, settings_path = isolated_settings
        monkeypatch.setenv("OPENAI_API_KEY", "test-token")

        manager.add_model("OpenAI", "gpt-4o-mini", streaming=True)
        manager.add_model("Anthropic", "claude-3-5-sonnet")
        manager.set_current_model("OpenAI", "gpt-4o-mini")

        models, current_model = manager.get_models()
        model_info = manager.get_model_info("OpenAI", "gpt-4o-mini")

        assert len(models) == 2
        assert current_model["provider"] == "OpenAI"
        assert current_model["model_name"] == "gpt-4o-mini"
        assert model_info["provider"] == "OpenAI"
        assert model_info["model_name"] == "gpt-4o-mini"
        assert model_info["access_token"] == "test-token"
        assert model_info["api_endpoint"] == "https://api.openai.com/v1"
        assert settings_path.exists()

    def test_default_openai_endpoint_is_base_url(self, isolated_settings):
        """OpenAI по умолчанию хранит base URL, а не полный chat endpoint."""
        manager, _ = isolated_settings

        provider_settings = manager.get_provider_settings("OpenAI")

        assert provider_settings["api_endpoint"] == "https://api.openai.com/v1"

    def test_default_main_openai_compatible_providers_are_available(
        self, isolated_settings
    ):
        """Основные OpenAI-совместимые провайдеры присутствуют в дефолтном каталоге."""
        manager, _ = isolated_settings

        assert (
            manager.get_provider_settings("Groq")["api_endpoint"]
            == "https://api.groq.com/openai/v1/chat/completions"
        )
        assert (
            manager.get_provider_settings("DeepSeek")["access_token_env"]
            == "DEEPSEEK_API_KEY"
        )
        assert (
            manager.get_provider_settings("Perplexity")["api_endpoint"]
            == "https://api.perplexity.ai/chat/completions"
        )

    def test_load_settings_migrates_legacy_current_model(self, isolated_settings):
        """Старый строковый models.current мигрируется без падения."""
        manager, settings_path = isolated_settings

        settings_path.write_text(
            """
{
  "models": {
    "available": [
      {
        "provider": "OpenAI",
        "model_name": "gpt-4o-mini",
        "streaming": true
      }
    ],
    "current": "gpt-4o-mini"
  },
  "providers": {
    "OpenAI": {
      "access_token_env": "OPENAI_API_KEY",
      "api_endpoint": "https://api.openai.com/v1/chat/completions"
    }
  }
}
""".strip(),
            encoding="utf-8",
        )

        manager.reset_instance()
        reloaded_manager = manager.__class__(settings_file=str(settings_path))
        models, current_model = reloaded_manager.get_models()

        assert len(models) == 1
        assert current_model["provider"] == "OpenAI"
        assert current_model["model_name"] == "gpt-4o-mini"
        assert (
            reloaded_manager.get_provider_settings("OpenAI")["api_endpoint"]
            == "https://api.openai.com/v1"
        )
