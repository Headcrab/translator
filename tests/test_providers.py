import pytest
from unittest.mock import Mock
from providers.anthropic_provider import AnthropicProvider
from providers.llm_provider_factory import LLMProviderFactory
from providers.base_provider import BaseProvider
from providers.openai_provider import OpenAIProvider
from providers.openrouter_provider import OpenRouterProvider
from providers.yandex_provider import YandexProvider
from providers.custom_provider import CustomProvider


class TestLLMProviderFactory:
    def test_get_provider_openai(self):
        """тест получения OpenAI провайдера"""
        model_info = {
            "provider": "OpenAI",
            "api_endpoint": "https://api.openai.com/v1",
            "model_name": "gpt-3.5-turbo",
            "access_token": "test_token",
        }

        provider = LLMProviderFactory.get_provider(model_info)

        assert isinstance(provider, OpenAIProvider)
        assert provider.model_info == model_info

    def test_get_provider_anthropic(self):
        """тест получения Anthropic провайдера"""
        model_info = {
            "provider": "Anthropic",
            "api_endpoint": "https://api.anthropic.com/v1",
            "model_name": "claude-3",
            "access_token": "test_token",
        }

        provider = LLMProviderFactory.get_provider(model_info)

        assert isinstance(provider, AnthropicProvider)
        assert provider.model_info == model_info

    def test_get_provider_invalid(self):
        """тест получения несуществующего провайдера"""
        model_info = {
            "provider": "InvalidProvider",
            "api_endpoint": "https://test.com",
            "model_name": "test",
            "access_token": "test_token",
        }

        with pytest.raises(ValueError, match="Неизвестный провайдер"):
            LLMProviderFactory.get_provider(model_info)

    def test_get_provider_yandex(self):
        """тест получения Yandex GPT провайдера"""
        model_info = {
            "provider": "Yandex",
            "api_endpoint": "https://llm.api.cloud.yandex.net/foundationModels/v1/completion",
            "model_name": "yandexgpt-lite",
            "access_token": "test_token",
            "folder_id": "test_folder_id",
        }

        provider = LLMProviderFactory.get_provider(model_info)

        assert isinstance(provider, YandexProvider)
        assert provider.model_info == model_info

    def test_get_provider_openrouter(self):
        """тест получения OpenRouter провайдера"""
        model_info = {
            "provider": "OpenRouter",
            "api_endpoint": "https://openrouter.ai/api/v1/chat/completions",
            "model_name": "openai/gpt-4o-mini",
            "access_token": "test_token",
        }

        provider = LLMProviderFactory.get_provider(model_info)

        assert isinstance(provider, OpenRouterProvider)
        assert provider.model_info == model_info

    def test_get_provider_groq_uses_custom_provider(self):
        """OpenAI-совместимые провайдеры маршрутизируются через CustomProvider."""
        model_info = {
            "provider": "Groq",
            "api_endpoint": "https://api.groq.com/openai/v1/chat/completions",
            "model_name": "llama-3.3-70b-versatile",
            "access_token": "test_token",
        }

        provider = LLMProviderFactory.get_provider(model_info)

        assert isinstance(provider, CustomProvider)
        assert provider.model_info == model_info


class TestYandexProvider:
    def test_yandex_provider_initialization(self):
        """тест инициализации Yandex провайдера"""
        model_info = {
            "api_endpoint": "https://llm.api.cloud.yandex.net/foundationModels/v1/completion",
            "model_name": "yandexgpt-lite",
            "access_token": "test-token",
            "folder_id": "test-folder-id",
        }

        provider = YandexProvider(model_info)
        assert (
            provider.api_endpoint
            == "https://llm.api.cloud.yandex.net/foundationModels/v1/completion"
        )
        assert provider.model_name == "yandexgpt-lite"
        assert provider.access_token == "test-token"
        assert provider.folder_id == "test-folder-id"

    def test_yandex_provider_missing_folder_id(self):
        """тест что folder_id обязателен для Yandex провайдера"""
        model_info = {
            "api_endpoint": "https://llm.api.cloud.yandex.net/foundationModels/v1/completion",
            "model_name": "yandexgpt-lite",
            "access_token": "test-token",
        }

        with pytest.raises(ValueError, match="folder_id обязателен для Yandex GPT"):
            YandexProvider(model_info)

    @pytest.mark.asyncio
    async def test_yandex_get_available_models(self):
        """тест получения доступных моделей Yandex GPT"""
        model_info = {
            "api_endpoint": "https://llm.api.cloud.yandex.net/foundationModels/v1/completion",
            "model_name": "yandexgpt-lite",
            "access_token": "test-token",
            "folder_id": "test-folder-id",
        }

        provider = YandexProvider(model_info)
        models = await provider.get_available_models()

        assert len(models) == 2
        assert models[0]["model_name"] == "yandexgpt-lite"
        assert models[1]["model_name"] == "yandexgpt"


class TestBaseProvider:
    class MockProvider(BaseProvider):
        async def translate(self, messages, target_lang, streaming_callback=None):
            return "mock translation"

        async def get_available_models(self):
            return []

    def test_base_provider_initialization(self):
        """тест инициализации базового провайдера"""

        model_info = {
            "api_endpoint": "https://api.test.com",
            "model_name": "test-model",
            "access_token": "test-token",
        }

        provider = self.MockProvider(model_info)
        assert provider.api_endpoint == "https://api.test.com"
        assert provider.model_name == "test-model"
        assert provider.access_token == "test-token"

    def test_mask_headers_hides_secrets(self):
        """чувствительные заголовки должны маскироваться при логировании"""
        provider = self.MockProvider(
            {
                "api_endpoint": "https://api.test.com",
                "model_name": "test-model",
                "access_token": "test-token",
            }
        )

        masked = provider._mask_headers(
            {
                "Authorization": "Bearer super-secret-token",
                "x-api-key": "0123456789",
                "Content-Type": "application/json",
            }
        )

        assert masked["Authorization"] == "Bear***oken"
        assert masked["x-api-key"] == "0123***6789"
        assert masked["Content-Type"] == "application/json"

    @pytest.mark.asyncio
    async def test_log_http_request_masks_sensitive_headers(self, caplog):
        """debug лог не должен печатать полный токен"""
        provider = self.MockProvider(
            {
                "api_endpoint": "https://api.test.com",
                "model_name": "test-model",
                "access_token": "test-token",
            }
        )
        provider._is_debug_mode = Mock(return_value=True)

        with caplog.at_level("DEBUG"):
            await provider._log_http_request(
                "POST",
                "https://api.test.com/v1",
                {"Authorization": "Bearer super-secret-token"},
                {"hello": "world"},
            )

        assert "super-secret-token" not in caplog.text
        assert "Bear***oken" in caplog.text

    @pytest.mark.asyncio
    async def test_base_provider_abstract_methods(self):
        """тест что абстрактные методы должны быть реализованы"""
        # Проверяем что BaseProvider нельзя инстанциировать
        model_info = {
            "api_endpoint": "https://api.test.com",
            "model_name": "test-model",
            "access_token": "test-token",
        }

        with pytest.raises(TypeError):
            BaseProvider(model_info)


class TestOpenAIProvider:
    def test_openai_base_url_keeps_normalized_base_endpoint(self):
        """endpoint OpenAI хранится как base url или нормализуется к нему"""
        provider = OpenAIProvider(
            {
                "provider": "OpenAI",
                "api_endpoint": "https://api.openai.com/v1/chat/completions",
                "model_name": "gpt-4o-mini",
                "access_token": "test_token",
            }
        )

        assert provider._get_base_url() == "https://api.openai.com/v1"
        assert (
            provider._get_chat_completions_url()
            == "https://api.openai.com/v1/chat/completions"
        )

    def test_openai_base_url_defaults_to_official_v1(self):
        """при пустом endpoint OpenAI использует дефолтный base url"""
        provider = OpenAIProvider(
            {
                "provider": "OpenAI",
                "model_name": "gpt-4o-mini",
                "access_token": "test_token",
            }
        )

        assert provider._get_base_url() == "https://api.openai.com/v1"
        assert provider._get_chat_completions_url().endswith("/v1/chat/completions")
