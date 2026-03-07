"""Реализация провайдера для Yandex GPT."""

from typing import Any, Dict, Optional, Callable, Coroutine, List
from providers.base_provider import BaseProvider
import aiohttp
import json
import logging

logger = logging.getLogger(__name__)


class YandexProvider(BaseProvider):
    """Провайдер для работы с Yandex GPT API."""

    def __init__(self, model_info: Dict[str, Any]):
        super().__init__(model_info)
        # Yandex GPT требует дополнительно folder_id
        self.folder_id = model_info.get("folder_id")
        if not self.folder_id:
            raise ValueError("folder_id обязателен для Yandex GPT")

    async def translate(
        self,
        messages: list,
        target_lang: str,
        streaming_callback: Optional[Callable[[str], Coroutine]] = None,
    ) -> str:
        """Переводит текст используя Yandex GPT API."""

        # Конвертируем messages в формат Yandex GPT
        yandex_messages = []
        for msg in messages:
            if not isinstance(msg, dict) or "role" not in msg or "content" not in msg:
                logger.error(f"Неверный формат сообщения: {msg}")
                continue

            role = msg["role"]
            content = msg["content"]
            if not content or not content.strip():
                logger.warning(f"Пустое содержимое в сообщении с ролью {role}")
                continue

            if role == "user":
                yandex_messages.append({"role": "user", "text": content})
            elif role == "assistant":
                yandex_messages.append({"role": "assistant", "text": content})
            elif role == "system":
                yandex_messages.append({"role": "system", "text": content})
            else:
                logger.warning(f"Неизвестная роль сообщения: {role}")

        if not yandex_messages:
            raise ValueError("Нет валидных сообщений для отправки")

        # Yandex часто отвечает 400, если первое сообщение не system. Убедимся, что system в начале
        yandex_messages.sort(key=lambda m: 0 if m["role"] == "system" else 1)

        # Формируем modelUri. Добавляем '/latest', если версия не указана
        model_name = self.model_name or "yandexgpt-lite"
        if not model_name.endswith(("/latest", "/rc")):
            model_name_versioned = f"{model_name}/latest"
        else:
            model_name_versioned = model_name
        model_uri = f"gpt://{self.folder_id}/{model_name_versioned}"

        if self._is_debug_mode():
            logger.debug(f"Yandex modelUri: {model_uri}")
            logger.debug(f"folder_id: {self.folder_id}")
            logger.debug(f"model_name: {self.model_name}")
            logger.debug(f"messages count: {len(yandex_messages)}")

        prompt = {
            "modelUri": model_uri,
            "completionOptions": {
                "stream": False,
                "temperature": 0.6,
                "maxTokens": 2000,
            },
            "messages": yandex_messages,
        }

        # Формируем заголовки авторизации (trim на всякий случай)
        token = (self.access_token or "").strip()
        if token.startswith(("Bearer ", "Api-Key ")):
            auth_value = token
        else:
            # по умолчанию считаем, что передан API Key сервиса
            auth_value = f"Api-Key {token}"

        headers = {"Content-Type": "application/json", "Authorization": auth_value}

        # Для IAM-токена требуется указать папку заголовком
        if auth_value.startswith("Bearer ") and self.folder_id:
            headers["x-folder-id"] = self.folder_id

        # Используем endpoint из конфигурации или дефолтный
        url = (
            self.api_endpoint
            or "https://llm.api.cloud.yandex.net/foundationModels/v1/completion"
        )

        if self._is_debug_mode():
            logger.debug(f"Using Yandex API endpoint: {url}")

        await self._log_http_request("POST", url, headers, prompt)

        async with aiohttp.ClientSession() as session:
            async with session.post(url, headers=headers, json=prompt) as response:
                response_text = await response.text()

                # Подробный лог ответа
                await self._log_http_response(response, response_text)

                if response.status != 200:
                    # Пытаемся отдать пользователю понятное сообщение от Yandex
                    try:
                        data = json.loads(response_text)
                        message = None
                        if isinstance(data, dict):
                            message = data.get("message") or data.get("error_message")
                            err = data.get("error")
                            if not message and isinstance(err, dict):
                                message = err.get("message") or err.get("description")
                            if not message and isinstance(err, str):
                                message = err
                            # иногда детали приходят в details
                            if (
                                not message
                                and isinstance(data.get("details"), list)
                                and data["details"]
                            ):
                                detail = data["details"][0]
                                if isinstance(detail, dict):
                                    message = detail.get("message") or detail.get(
                                        "reason"
                                    )
                        if not message:
                            message = response.reason or "Bad Request"
                        raise Exception(
                            f"Ошибка перевода в Yandex: {message} (HTTP {response.status})"
                        )
                    except (TypeError, ValueError, json.JSONDecodeError):
                        # если парсинг не удался - стандартная обработка
                        await self._handle_http_error(response, "перевода")

                result = await response.json()

                # Извлекаем ответ из формата Yandex GPT
                if "result" in result and "alternatives" in result["result"]:
                    alternatives = result["result"]["alternatives"]
                    if alternatives and "message" in alternatives[0]:
                        return alternatives[0]["message"]["text"].strip()

                raise Exception("Неожиданный формат ответа от Yandex GPT")

    async def get_available_models(self) -> List[Dict[str, Any]]:
        """Возвращает список доступных моделей Yandex GPT."""
        # Yandex GPT API не предоставляет endpoint для получения списка моделей
        # Возвращаем известные модели
        return [
            {
                "name": "Yandex GPT Lite",
                "model_name": "yandexgpt-lite",
                "description": "Быстрая модель Yandex GPT с базовыми возможностями",
            },
            {
                "name": "Yandex GPT",
                "model_name": "yandexgpt",
                "description": "Полная модель Yandex GPT с расширенными возможностями",
            },
        ]
