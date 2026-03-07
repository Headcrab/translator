"""Вспомогательные async-обертки для фонового перевода."""

from typing import Optional, Callable, Awaitable
import logging

from llm_api import LLMApi

logger = logging.getLogger(__name__)


async def perform_translation(
    api: LLMApi,
    text: str,
    target_lang: str,
    streaming_callback: Optional[Callable[[str], Awaitable[None]]] = None,
) -> str:
    """Запускает перевод через уже подготовленный экземпляр ``LLMApi``."""
    try:
        return await api.translate(
            text,
            target_lang,
            streaming_callback=streaming_callback,
        )
    except Exception as error:
        logger.error("Ошибка при выполнении перевода: %s", error)
        raise
