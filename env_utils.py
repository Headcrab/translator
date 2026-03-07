"""Утилиты для загрузки переменных окружения из .env."""

from __future__ import annotations

import os
import sys
from typing import Iterable, List


def _default_env_paths() -> List[str]:
    """Возвращает стандартные кандидаты для поиска .env."""
    candidates = [
        os.path.join(os.getcwd(), ".env"),
        os.path.join(os.path.dirname(os.path.abspath(sys.argv[0])), ".env"),
    ]

    unique_candidates = []
    seen = set()
    for candidate in candidates:
        normalized = os.path.abspath(candidate)
        if normalized not in seen:
            seen.add(normalized)
            unique_candidates.append(normalized)
    return unique_candidates


def _parse_env_value(raw_value: str) -> str:
    """Парсит значение из .env, поддерживая простые quoted/unquoted значения."""
    value = raw_value.strip()
    if not value:
        return ""

    if len(value) >= 2 and value[0] == value[-1] and value[0] in {'"', "'"}:
        unwrapped = value[1:-1]
        if value[0] == '"':
            return bytes(unwrapped, "utf-8").decode("unicode_escape")
        return unwrapped

    comment_index = value.find(" #")
    if comment_index >= 0:
        value = value[:comment_index]
    return value.strip()


def load_env_files(
    env_paths: Iterable[str] | None = None, override: bool = False
) -> List[str]:
    """Загружает переменные из .env файлов в os.environ."""
    loaded_files = []

    for env_path in env_paths or _default_env_paths():
        if not env_path or not os.path.isfile(env_path):
            continue

        with open(env_path, "r", encoding="utf-8") as env_file:
            for raw_line in env_file:
                line = raw_line.strip()
                if not line or line.startswith("#"):
                    continue

                if line.startswith("export "):
                    line = line[7:].strip()

                if "=" not in line:
                    continue

                key, raw_value = line.split("=", 1)
                key = key.strip()
                if not key:
                    continue

                if not override and key in os.environ:
                    continue

                os.environ[key] = _parse_env_value(raw_value)

        loaded_files.append(os.path.abspath(env_path))

    return loaded_files
