"""Утилиты для загрузки переменных окружения из .env."""

from __future__ import annotations

import os
import re
import sys
from typing import Iterable, List

_ENV_KEY_RE = re.compile(r"^[A-Za-z_][A-Za-z0-9_]*$")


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


def _default_writable_env_path() -> str:
    """Возвращает путь .env для записи новых значений."""
    for env_path in _default_env_paths():
        if os.path.isfile(env_path):
            return env_path
    return _default_env_paths()[0]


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


def _format_env_value(value: str) -> str:
    """Форматирует значение для записи в .env."""
    if value == "":
        return '""'

    has_spaces = any(ch.isspace() for ch in value)
    needs_quotes = has_spaces or any(ch in value for ch in ("#", '"', "'"))
    if not needs_quotes:
        return value

    if "'" not in value:
        return f"'{value}'"

    escaped_value = value.replace("\\", "\\\\").replace('"', '\\"')
    return f'"{escaped_value}"'


def _split_env_assignment(line: str) -> tuple[str | None, bool]:
    """Возвращает имя переменной из строки .env и флаг export."""
    stripped = line.strip()
    if not stripped or stripped.startswith("#"):
        return None, False

    has_export = stripped.startswith("export ")
    if has_export:
        stripped = stripped[7:].strip()

    if "=" not in stripped:
        return None, has_export

    key = stripped.split("=", 1)[0].strip()
    return key or None, has_export


def set_env_value(env_key: str, env_value: str, env_path: str | None = None) -> str:
    """Сохраняет переменную в .env и текущем os.environ."""
    env_key = env_key.strip()
    if not _ENV_KEY_RE.match(env_key):
        raise ValueError("Некорректное имя переменной окружения.")

    if "\n" in env_value or "\r" in env_value:
        raise ValueError("Значение переменной окружения должно быть одной строкой.")

    target_path = os.path.abspath(env_path or _default_writable_env_path())
    target_dir = os.path.dirname(target_path)
    if target_dir:
        os.makedirs(target_dir, exist_ok=True)

    lines: list[str] = []
    if os.path.exists(target_path):
        with open(target_path, "r", encoding="utf-8") as env_file:
            lines = env_file.readlines()

    formatted_value = _format_env_value(env_value)
    updated = False
    output_lines = []

    for line in lines:
        key, has_export = _split_env_assignment(line)
        if key == env_key:
            if not updated:
                prefix = "export " if has_export else ""
                output_lines.append(f"{prefix}{env_key}={formatted_value}\n")
            updated = True
        else:
            output_lines.append(line)

    if not updated:
        if output_lines and not output_lines[-1].endswith("\n"):
            output_lines[-1] = f"{output_lines[-1]}\n"
        output_lines.append(f"{env_key}={formatted_value}\n")

    with open(target_path, "w", encoding="utf-8") as env_file:
        env_file.writelines(output_lines)

    os.environ[env_key] = env_value
    return target_path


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
