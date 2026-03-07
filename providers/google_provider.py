"""Провайдер для работы с Google AI API."""

import aiohttp
import json
from typing import List, Dict, Any, Optional, Callable, Coroutine
from .base_provider import BaseProvider
import logging


class GoogleProvider(BaseProvider):
    """Класс для работы с Google AI API."""

    def __init__(self, model_info: Dict[str, Any]):
        super().__init__(model_info)
        self.api_endpoint = (
            self.api_endpoint or "https://generativelanguage.googleapis.com/v1beta"
        ).rstrip("/")

    async def translate(
        self,
        messages: List[Dict[str, str]],
        target_lang: str,
        streaming_callback: Optional[Callable[[str], Coroutine]] = None,
    ) -> str:
        """Выполняет перевод текста через Gemini REST API."""
        headers = {
            "Content-Type": "application/json",
            "x-goog-api-key": self.access_token,
        }
        payload = self._build_generate_content_payload(messages)
        endpoint = (
            "streamGenerateContent?alt=sse" if streaming_callback else "generateContent"
        )
        url = f"{self.api_endpoint}/{self._normalize_model_name()}:{endpoint}"

        await self._log_http_request("POST", url, headers, payload)

        try:
            async with aiohttp.ClientSession() as session:
                async with session.post(url, headers=headers, json=payload) as response:
                    if response.status != 200:
                        response_text = await response.text()
                        await self._log_http_response(response, response_text)
                        await self._handle_http_error(response, "перевода")

                    if not streaming_callback:
                        response_text = await response.text()
                        await self._log_http_response(response, response_text)
                        result = json.loads(response_text)
                        return self._extract_text(result)

                    full_response = []
                    async for line in response.content:
                        if not line:
                            continue

                        decoded_line = line.decode("utf-8").strip()
                        if not decoded_line.startswith("data: "):
                            continue

                        payload_str = decoded_line[6:]
                        if payload_str == "[DONE]":
                            break

                        try:
                            chunk = json.loads(payload_str)
                        except json.JSONDecodeError:
                            continue

                        text_chunk = self._extract_text(chunk)
                        if not text_chunk:
                            continue

                        full_response.append(text_chunk)
                        await streaming_callback(text_chunk)

                    return "".join(full_response)

        except Exception as e:
            logging.error("Ошибка Google AI API: %s", e)
            raise

    async def get_available_models(self) -> List[Dict[str, Any]]:
        """Получает список доступных Gemini моделей через REST API."""
        headers = {"x-goog-api-key": self.access_token, "Accept": "application/json"}
        url = f"{self.api_endpoint}/models"

        try:
            async with aiohttp.ClientSession() as session:
                async with session.get(url, headers=headers) as response:
                    response_text = await response.text()
                    await self._log_http_response(response, response_text)

                    if response.status != 200:
                        await self._handle_http_error(
                            response, "получения списка моделей"
                        )

                    result = json.loads(response_text)
                    chat_models = []
                    for model in result.get("models", []):
                        methods = model.get("supportedGenerationMethods", [])
                        if "generateContent" not in methods:
                            continue

                        model_name = model.get("name")
                        if not model_name:
                            continue

                        chat_models.append(
                            {
                                "name": f"Google - {model_name}",
                                "model_name": model_name,
                                "description": model.get(
                                    "description", f"Google {model_name} model"
                                ),
                            }
                        )

                    return sorted(chat_models, key=lambda x: x["model_name"])

        except Exception as e:
            logging.error("Error getting Google models: %s", e)
            return []

    def _normalize_model_name(self) -> str:
        """Приводит имя модели к формату Gemini REST API."""
        if self.model_name.startswith("models/"):
            return self.model_name
        return f"models/{self.model_name}"

    def _build_generate_content_payload(
        self, messages: List[Dict[str, str]]
    ) -> Dict[str, Any]:
        """Преобразует сообщения в формат Gemini generateContent."""
        contents = []
        system_instruction = None

        for msg in messages:
            role = msg["role"]
            content = msg["content"]

            if role == "system":
                system_instruction = {"parts": [{"text": content}]}
                continue

            contents.append(
                {
                    "role": "model" if role == "assistant" else "user",
                    "parts": [{"text": content}],
                }
            )

        payload: Dict[str, Any] = {
            "contents": contents,
            "generationConfig": {"temperature": 0.3},
        }
        if system_instruction:
            payload["system_instruction"] = system_instruction
        return payload

    @staticmethod
    def _extract_text(response: Dict[str, Any]) -> str:
        """Извлекает текст из ответа Gemini."""
        texts = []
        for candidate in response.get("candidates", []):
            content = candidate.get("content", {})
            for part in content.get("parts", []):
                text = part.get("text")
                if text:
                    texts.append(text)
        return "".join(texts)
