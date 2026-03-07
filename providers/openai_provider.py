"""Реализация провайдера для OpenAI."""

from typing import Any, Dict, Optional, Callable, Coroutine, List
from providers.base_provider import BaseProvider
import aiohttp
import json
import logging


class OpenAIProvider(BaseProvider):
    """Провайдер для работы с OpenAI API."""

    def _get_base_url(self) -> str:
        """Возвращает базовый URL OpenAI API без `/chat/completions`."""
        base_url = (self.api_endpoint or "https://api.openai.com/v1").rstrip("/")
        if base_url.endswith("/chat/completions"):
            return base_url[: -len("/chat/completions")]
        return base_url

    def _get_chat_completions_url(self) -> str:
        """Возвращает endpoint для chat completions."""
        return f"{self._get_base_url()}/chat/completions"

    def _get_headers(self) -> Dict[str, str]:
        """Формирует заголовки для OpenAI API."""
        return {
            "Content-Type": "application/json",
            "Authorization": f"Bearer {self.access_token}",
        }

    async def translate(
        self,
        messages: list,
        target_lang: str,
        streaming_callback: Optional[Callable[[str], Coroutine]] = None,
    ) -> str:
        if self.model_info.get("streaming", False) and streaming_callback:
            return await self._streaming_translate(messages, streaming_callback)
        return await self._regular_translate(messages)

    async def _streaming_translate(self, messages, callback):
        headers = self._get_headers()
        data = {
            "model": self.model_name,
            "messages": messages,
            "temperature": 0.7,
            "stream": True,
        }
        full_translation = []
        url = self._get_chat_completions_url()

        await self._log_http_request("POST", url, headers, data)

        try:
            async with aiohttp.ClientSession() as session:
                async with session.post(url, headers=headers, json=data) as response:
                    if response.status != 200:
                        error_text = await response.text()
                        await self._log_http_response(response, error_text)
                        await self._handle_http_error(response, "потокового перевода")

                    async for line in response.content:
                        if not line:
                            continue

                        decoded_line = line.decode("utf-8").strip()
                        if not decoded_line.startswith("data: "):
                            continue

                        payload = decoded_line[6:]
                        if payload == "[DONE]":
                            break

                        try:
                            chunk_data = json.loads(payload)
                        except json.JSONDecodeError:
                            continue

                        choices = chunk_data.get("choices") or []
                        if not choices:
                            continue

                        delta = choices[0].get("delta", {}).get("content", "")
                        if isinstance(delta, list):
                            delta = "".join(
                                item.get("text", "")
                                for item in delta
                                if isinstance(item, dict)
                            )

                        if not delta:
                            continue

                        full_translation.append(delta)
                        if callback:
                            try:
                                await callback(delta)
                            except Exception as e:
                                logging.error("Callback error: %s", e)

            return "".join(full_translation) or ""

        except Exception as e:
            logging.error("Streaming error: %s", e)
            return "Ошибка перевода"

    async def _regular_translate(self, messages: list) -> str:
        headers = self._get_headers()
        data = {"model": self.model_name, "messages": messages, "temperature": 0.7}
        url = self._get_chat_completions_url()
        await self._log_http_request("POST", url, headers, data)

        async with aiohttp.ClientSession() as session:
            async with session.post(url, headers=headers, json=data) as response:
                response_text = await response.text()
                await self._log_http_response(response, response_text)

                if response.status != 200:
                    await self._handle_http_error(response, "перевода")

                result = await response.json()
                return result["choices"][0]["message"]["content"].strip()

    async def get_available_models(self) -> List[Dict[str, Any]]:
        """Получает список доступных моделей от OpenAI."""
        headers = {
            "Authorization": f"Bearer {self.access_token}",
            "Accept": "application/json",
        }
        url = f"{self._get_base_url()}/models"

        try:
            async with aiohttp.ClientSession() as session:
                async with session.get(url, headers=headers) as response:
                    response_text = await response.text()
                    await self._log_http_response(response, response_text)

                    if response.status != 200:
                        await self._handle_http_error(
                            response, "получения списка моделей"
                        )

                    result = await response.json()
                    chat_models = []
                    for model in result.get("data", []):
                        model_id = model.get("id")
                        if not model_id or not self._is_chat_model(model_id):
                            continue

                        chat_models.append(
                            {
                                "name": f"OpenAI - {model_id}",
                                "model_name": model_id,
                                "description": self._describe_model(model_id),
                            }
                        )

                    return sorted(chat_models, key=lambda x: x["model_name"])

        except Exception as e:
            logging.error("Error getting OpenAI models: %s", e)
            return []

    @staticmethod
    def _is_chat_model(model_id: str) -> bool:
        """Фильтрует модели, пригодные для чата/генерации текста."""
        return model_id.startswith(
            ("gpt-", "chatgpt-", "o1", "o3", "o4", "text-davinci-")
        )

    @staticmethod
    def _describe_model(model_id: str) -> str:
        """Возвращает краткое описание модели по ее идентификатору."""
        if "gpt-4" in model_id or model_id.startswith(("o1", "o3", "o4")):
            return "Продвинутая модель OpenAI для сложных задач"
        if "gpt-3.5" in model_id:
            return "Быстрая и эффективная модель OpenAI"
        if "text-davinci" in model_id:
            return "Классическая модель OpenAI Davinci"
        return f"OpenAI {model_id} model"
