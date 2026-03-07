import pytest
from unittest.mock import AsyncMock, patch

from llm_api import LLMApi


class TestIntegration:
    """Интеграционные тесты основного потока приложения."""

    def test_settings_to_llm_api_integration(self, isolated_settings):
        """LLMApi получает тот же SettingsManager и model_info."""
        settings, _ = isolated_settings
        model_info = {
            "provider": "OpenAI",
            "api_endpoint": "https://api.openai.com/v1",
            "model_name": "gpt-3.5-turbo",
            "access_token": "test_token",
        }

        with patch("llm_api.LLMProviderFactory.get_provider"):
            api = LLMApi(model_info, settings)
            assert api.settings_manager == settings
            assert api.model_info == model_info

    @pytest.mark.asyncio
    async def test_full_translation_flow(self, isolated_settings):
        """Полный поток перевода формирует корректные сообщения."""
        settings, _ = isolated_settings
        model_info = {
            "provider": "OpenAI",
            "api_endpoint": "https://api.openai.com/v1",
            "model_name": "gpt-3.5-turbo",
            "access_token": "test_token",
        }

        mock_provider = AsyncMock()
        mock_provider.translate.return_value = "Hello world"

        with patch(
            "llm_api.LLMProviderFactory.get_provider", return_value=mock_provider
        ):
            api = LLMApi(model_info, settings)
            result = await api.translate("Привет мир", "English")

            assert result == "Hello world"
            mock_provider.translate.assert_called_once()
            call_args = mock_provider.translate.call_args[0]
            messages = call_args[0]
            target_lang = call_args[1]

            assert target_lang == "English"
            assert len(messages) == 2
            assert messages[0]["role"] == "system"
            assert messages[1]["role"] == "user"
            assert messages[1]["content"] == "Привет мир"

    def test_hotkey_settings_integration(self, isolated_settings):
        """Настройки hotkey сохраняются и читаются обратно."""
        settings, _ = isolated_settings
        settings.set_hotkey(["ctrl", "shift"], "T")
        modifiers, key = settings.get_hotkey()

        assert modifiers == ["ctrl", "shift"]
        assert key == "T"
        assert "+".join(modifiers) + "+" + key == "ctrl+shift+T"

    def test_model_management_flow(self, isolated_settings, monkeypatch):
        """Поток управления моделями работает на текущем контракте."""
        settings, _ = isolated_settings
        monkeypatch.setenv("OPENAI_API_KEY", "test_token")

        settings.add_model("OpenAI", "gpt-3.5-turbo", streaming=True)
        settings.set_current_model("OpenAI", "gpt-3.5-turbo")
        model_info = settings.get_model_info("OpenAI", "gpt-3.5-turbo")
        models, current_model = settings.get_models()

        assert model_info is not None
        assert model_info["provider"] == "OpenAI"
        assert model_info["model_name"] == "gpt-3.5-turbo"
        assert model_info["access_token"] == "test_token"
        assert len(models) == 1
        assert current_model["provider"] == "OpenAI"
        assert current_model["model_name"] == "gpt-3.5-turbo"
