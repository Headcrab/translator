import json
import os
import sys


OPENAI_COMPATIBLE_PROVIDER_DEFAULTS = {
    "OpenRouter": {
        "access_token_env": "OPENROUTER_API_KEY",
        "api_endpoint": "https://openrouter.ai/api/v1/chat/completions",
    },
    "Groq": {
        "access_token_env": "GROQ_API_KEY",
        "api_endpoint": "https://api.groq.com/openai/v1/chat/completions",
    },
    "DeepSeek": {
        "access_token_env": "DEEPSEEK_API_KEY",
        "api_endpoint": "https://api.deepseek.com/v1/chat/completions",
    },
    "Mistral": {
        "access_token_env": "MISTRAL_API_KEY",
        "api_endpoint": "https://api.mistral.ai/v1/chat/completions",
    },
    "xAI": {
        "access_token_env": "XAI_API_KEY",
        "api_endpoint": "https://api.x.ai/v1/chat/completions",
    },
    "Together": {
        "access_token_env": "TOGETHER_API_KEY",
        "api_endpoint": "https://api.together.xyz/v1/chat/completions",
    },
    "Perplexity": {
        "access_token_env": "PERPLEXITY_API_KEY",
        "api_endpoint": "https://api.perplexity.ai/chat/completions",
    },
    "Cerebras": {
        "access_token_env": "CEREBRAS_API_KEY",
        "api_endpoint": "https://api.cerebras.ai/v1/chat/completions",
    },
    "Nebius": {
        "access_token_env": "NEBIUS_API_KEY",
        "api_endpoint": "https://api.studio.nebius.ai/v1/chat/completions",
    },
}


class SettingsManager:
    _instance = None
    SETTINGS_FILE_ENV_VAR = "LLM_TRANSLATOR_SETTINGS_FILE"

    def __new__(cls, settings_file=None):
        resolved_settings_file = None
        if settings_file:
            resolved_settings_file = os.path.abspath(settings_file)

        if (
            cls._instance is None
            or resolved_settings_file
            and getattr(cls._instance, "settings_file", None) != resolved_settings_file
        ):
            cls._instance = super().__new__(cls)
        return cls._instance

    def __init__(self, settings_file=None):
        resolved_settings_file = self._resolve_settings_file(settings_file)
        if (
            not hasattr(self, "initialized")
            or getattr(self, "settings_file", None) != resolved_settings_file
        ):
            self.settings_file = resolved_settings_file
            self._save_fallback_attempted = False
            self._save_error_reported = False
            self.settings = self._load_settings()
            self.initialized = True

    @classmethod
    def reset_instance(cls):
        """Сбрасывает singleton-инстанс. Нужен для тестов и переинициализации."""
        cls._instance = None

    def _resolve_settings_file(self, settings_file=None):
        """Определяет итоговый путь к settings.json."""
        explicit_path = settings_file or os.getenv(self.SETTINGS_FILE_ENV_VAR)
        if explicit_path:
            return os.path.abspath(explicit_path)

        local_settings = os.path.abspath(
            os.path.join(os.path.dirname(sys.argv[0]), "settings.json")
        )
        user_settings = os.path.join(self._resolve_user_config_dir(), "settings.json")

        if os.path.exists(local_settings):
            return local_settings
        if os.path.exists(user_settings):
            return user_settings
        return local_settings

    def _load_settings(self):
        """Загружает настройки из файла. Если файла нет, возвращает дефолтные."""
        default_settings = {
            "window": {"x": 100, "y": 100, "width": 800, "height": 600},
            "settings_window": {
                "x": 150,
                "y": 150,
                "width": 800,
                "height": 600,
            },
            "providers": {
                "OpenAI": {
                    "access_token_env": "OPENAI_API_KEY",
                    "api_endpoint": "https://api.openai.com/v1",
                },
                "Anthropic": {
                    "access_token_env": "ANTHROPIC_API_KEY",
                    "api_endpoint": "https://api.anthropic.com/v1/messages",
                },
                "Google": {"access_token_env": "GOOGLE_API_KEY", "api_endpoint": ""},
                **OPENAI_COMPATIBLE_PROVIDER_DEFAULTS,
                "Yandex": {
                    "access_token_env": "YANDEX_API_KEY",
                    "api_endpoint": "https://llm.api.cloud.yandex.net/foundationModels/v1/completion",
                },
            },
            "languages": {
                "available": ["Русский", "English", "Deutsch", "Français", "Español"],
                "current": "English",
            },
            "models": {"available": [], "current": None},
            "prompts": {
                "available": [
                    {
                        "name": "Базовый",
                        "text": "Переведи следующий текст на указанный язык, сохраняя стиль и тон оригинала.",
                    },
                    {
                        "name": "Формальный",
                        "text": "Переведи следующий текст на указанный язык, используя формальный стиль и деловой тон.",
                    },
                    {
                        "name": "Разговорный",
                        "text": "Переведи следующий текст на указанный язык, используя разговорный стиль и неформальный тон.",
                    },
                ],
                "current": None,
            },
            "hotkey": {"modifiers": ["ctrl", "shift"], "key": "T"},
            "behavior": {"start_minimized": False, "minimize_to_tray_on_close": True},
            "theme": {"mode": "system"},
            "font": {"family": "Arial", "size": 12},
        }

        try:
            if os.path.exists(self.settings_file):
                with open(self.settings_file, "r", encoding="utf-8") as f:
                    loaded_settings = json.load(f)
                    self._update_dict_recursively(default_settings, loaded_settings)
            self._normalize_settings(default_settings)
            return default_settings
        except Exception as e:
            print(f"Ошибка при загрузке настроек: {e}")
            return default_settings

    def _update_dict_recursively(self, target, source):
        """Рекурсивно обновляет словарь, сохраняя структуру и дефолтные значения."""
        for key, value in source.items():
            if key in target:
                if isinstance(value, dict) and isinstance(target[key], dict):
                    self._update_dict_recursively(target[key], value)
                else:
                    target[key] = value

    def _normalize_settings(self, settings):
        """Приводит старые структуры настроек к текущему контракту."""
        openai_settings = settings.get("providers", {}).get("OpenAI", {})
        openai_endpoint = (openai_settings.get("api_endpoint") or "").rstrip("/")
        if openai_endpoint.endswith("/chat/completions"):
            openai_settings["api_endpoint"] = openai_endpoint[
                : -len("/chat/completions")
            ]

        for provider_name, defaults in OPENAI_COMPATIBLE_PROVIDER_DEFAULTS.items():
            provider_settings = settings.get("providers", {}).get(provider_name, {})
            endpoint = (provider_settings.get("api_endpoint") or "").rstrip("/")
            default_endpoint = defaults["api_endpoint"]
            if not endpoint:
                provider_settings["api_endpoint"] = default_endpoint
                continue

            if endpoint.endswith("/chat/completions"):
                provider_settings["api_endpoint"] = endpoint
                continue

            if endpoint.endswith("/v1") or endpoint.endswith("/openai/v1"):
                provider_settings["api_endpoint"] = f"{endpoint}/chat/completions"

        models_settings = settings.setdefault(
            "models", {"available": [], "current": None}
        )
        current_model = models_settings.get("current")
        if isinstance(current_model, str):
            matched_model = next(
                (
                    model
                    for model in models_settings.get("available", [])
                    if model.get("name") == current_model
                    or model.get("model_name") == current_model
                ),
                None,
            )
            models_settings["current"] = (
                {
                    "provider": matched_model["provider"],
                    "model_name": matched_model["model_name"],
                }
                if matched_model
                else None
            )
        elif current_model is not None and not isinstance(current_model, dict):
            models_settings["current"] = None

    def save_settings(self):
        """Сохраняет текущие настройки в файл."""
        try:
            settings_dir = os.path.dirname(self.settings_file)
            if settings_dir:
                os.makedirs(settings_dir, exist_ok=True)
            with open(self.settings_file, "w", encoding="utf-8") as f:
                json.dump(self.settings, f, indent=4, ensure_ascii=False)
            return
        except PermissionError as e:
            if not self._save_error_reported:
                print(f"Ошибка при сохранении настроек (нет доступа): {e}")
                self._save_error_reported = True
            if not self._save_fallback_attempted:
                self._save_fallback_attempted = True
                fallback_dir = self._resolve_user_config_dir()
                try:
                    os.makedirs(fallback_dir, exist_ok=True)
                    self.settings_file = os.path.join(fallback_dir, "settings.json")
                    with open(self.settings_file, "w", encoding="utf-8") as f:
                        json.dump(self.settings, f, indent=4, ensure_ascii=False)
                    print(
                        f"settings.json сохранен в безопасное место: {self.settings_file}"
                    )
                    return
                except Exception as inner:
                    print(f"Ошибка при сохранении настроек (fallback): {inner}")
        except Exception as e:
            print(f"Ошибка при сохранении настроек: {e}")

    def _resolve_user_config_dir(self) -> str:
        """Определяет директорию для пользовательских настроек OS-специфично."""
        if sys.platform.startswith("win"):
            base = os.getenv("APPDATA", os.path.expanduser("~"))
            return os.path.join(base, "LLMTranslator")
        if sys.platform == "darwin":
            return os.path.join(
                os.path.expanduser("~/Library/Application Support"), "LLMTranslator"
            )
        return os.path.join(os.path.expanduser("~/.config"), "llm_translator")

    def get_window_geometry(self):
        """Возвращает геометрию окна."""
        window = self.settings.get("window", {})
        return (
            window.get("x", 100),
            window.get("y", 100),
            window.get("width", 800),
            window.get("height", 600),
        )

    def set_window_geometry(self, x, y, width, height):
        """Устанавливает геометрию окна."""
        self.settings["window"] = {"x": x, "y": y, "width": width, "height": height}
        self.save_settings()

    def get_hotkey(self):
        """Возвращает настройки горячих клавиш."""
        hotkey = self.settings.get("hotkey", {})
        return (hotkey.get("modifiers", ["win"]), hotkey.get("key", "C"))

    def set_hotkey(self, modifiers, key):
        """Устанавливает настройки горячих клавиш."""
        self.settings["hotkey"] = {"modifiers": modifiers, "key": key}
        self.save_settings()

    def get_behavior(self):
        """Возвращает настройки поведения."""
        behavior = self.settings.get("behavior", {})
        return (
            behavior.get("start_minimized", False),
            behavior.get("minimize_to_tray_on_close", True),
        )

    def set_behavior(self, start_minimized, minimize_to_tray_on_close):
        """Устанавливает настройки поведения."""
        self.settings["behavior"] = {
            "start_minimized": start_minimized,
            "minimize_to_tray_on_close": minimize_to_tray_on_close,
        }
        self.save_settings()

    def get_languages(self):
        """Возвращает список доступных языков и текущий язык."""
        languages = self.settings.get("languages", {})
        return (
            languages.get("available", ["en", "ru", "kk"]),
            languages.get("current", "ru"),
        )

    def set_current_language(self, language):
        """Устанавливает текущий язык."""
        if "languages" not in self.settings:
            self.settings["languages"] = {
                "available": ["en", "ru", "kk"],
                "current": language,
            }
        else:
            self.settings["languages"]["current"] = language
        self.save_settings()

    def set_available_languages(self, languages):
        """Устанавливает список доступных языков."""
        if "languages" not in self.settings:
            self.settings["languages"] = {
                "available": languages,
                "current": languages[0] if languages else "ru",
            }
        else:
            self.settings["languages"]["available"] = languages
            if self.settings["languages"]["current"] not in languages:
                self.settings["languages"]["current"] = (
                    languages[0] if languages else "ru"
                )
        self.save_settings()

    def get_models(self):
        """Возвращает список доступных моделей и текущую модель."""
        models_config = self.settings.get("models", {}).get("available", [])
        current_model_config = self.settings.get("models", {}).get("current")
        if not isinstance(current_model_config, dict):
            current_model_config = None

        hydrated_models = []
        for model_conf in models_config:
            provider_name = model_conf["provider"]
            provider_settings = self.get_provider_settings(provider_name)

            access_token_env = provider_settings.get("access_token_env", "")
            access_token = os.getenv(access_token_env, "") if access_token_env else ""

            api_endpoint = provider_settings.get("api_endpoint")
            if not api_endpoint and provider_name.lower() == "yandex":
                api_endpoint = (
                    "https://llm.api.cloud.yandex.net/foundationModels/v1/completion"
                )

            hydrated_model = {
                **model_conf,
                "name": f"{model_conf['model_name']} - {provider_name}",
                "api_endpoint": api_endpoint or "",
                "access_token_env": access_token_env,
                "access_token": access_token,
            }

            if provider_name.lower() == "yandex":
                folder_id = provider_settings.get("folder_id")
                if folder_id:
                    hydrated_model["folder_id"] = folder_id
            hydrated_models.append(hydrated_model)

        current_model = None
        if current_model_config:
            current_model = next(
                (
                    m
                    for m in hydrated_models
                    if m["provider"] == current_model_config["provider"]
                    and m["model_name"] == current_model_config["model_name"]
                ),
                None,
            )

        return hydrated_models, current_model

    def add_model(self, provider, model_name, streaming=False):
        """Добавляет новую модель в список доступных."""
        if "models" not in self.settings:
            self.settings["models"] = {"available": [], "current": None}

        model = {"provider": provider, "model_name": model_name, "streaming": streaming}

        existing_model = next(
            (
                m
                for m in self.settings["models"]["available"]
                if m["provider"] == provider and m["model_name"] == model_name
            ),
            None,
        )

        if not existing_model:
            self.settings["models"]["available"].append(model)

        if not self.settings["models"]["current"]:
            self.settings["models"]["current"] = {
                "provider": provider,
                "model_name": model_name,
            }

        self.save_settings()

    def remove_model(self, provider, model_name):
        """Удаляет модель из списка доступных."""
        if "models" in self.settings:
            self.settings["models"]["available"] = [
                m
                for m in self.settings["models"]["available"]
                if not (m["provider"] == provider and m["model_name"] == model_name)
            ]

            current = self.settings["models"].get("current")
            if (
                current
                and current["provider"] == provider
                and current["model_name"] == model_name
            ):
                available = self.settings["models"]["available"]
                self.settings["models"]["current"] = available[0] if available else None

            self.save_settings()

    def set_current_model(self, provider, model_name):
        """Устанавливает текущую модель."""
        if "models" in self.settings and any(
            m["provider"] == provider and m["model_name"] == model_name
            for m in self.settings["models"]["available"]
        ):
            self.settings["models"]["current"] = {
                "provider": provider,
                "model_name": model_name,
            }
            self.save_settings()

    def set_model_access_token(self, model_name, access_token):
        """Устанавливает токен доступа для указанной модели."""
        if "models" in self.settings:
            for model in self.settings["models"]["available"]:
                if model["name"] == model_name:
                    model["access_token"] = access_token
                    self.save_settings()
                    break

    def get_model_info(self, provider=None, model_name=None):
        """Возвращает информацию о модели, включая ключ API из настроек провайдера."""
        if provider is None or model_name is None:
            current_config = self.settings.get("models", {}).get("current")
            if not current_config:
                available = self.settings.get("models", {}).get("available", [])
                if not available:
                    return None
                current_config = available[0]

            provider = current_config["provider"]
            model_name = current_config["model_name"]

        models, _ = self.get_models()
        model_info = next(
            (
                m
                for m in models
                if m["provider"] == provider and m["model_name"] == model_name
            ),
            None,
        )

        if model_info:
            access_token_env = model_info.get("access_token_env", "")
            model_info["access_token"] = (
                os.getenv(access_token_env, "") if access_token_env else ""
            )

            if model_info.get("provider", "").lower() == "yandex":
                provider_settings = self.get_provider_settings(model_info["provider"])
                folder_id = provider_settings.get("folder_id", "")
                if folder_id:
                    model_info["folder_id"] = folder_id

        return model_info

    def get_theme(self):
        """Возвращает настройки темы."""
        theme = self.settings.get("theme", {})
        return theme.get("mode", "system")

    def set_theme(self, mode):
        """Устанавливает настройки темы."""
        self.settings["theme"] = {"mode": mode}
        self.save_settings()

    def get_provider_settings(self, provider_name):
        """Возвращает настройки для конкретного провайдера."""
        return self.settings.get("providers", {}).get(provider_name, {})

    def set_provider_settings(
        self, provider_name, access_token_env, api_endpoint, folder_id=None
    ):
        """Устанавливает переменные окружения, endpoint и folder_id для провайдера."""
        if "providers" not in self.settings:
            self.settings["providers"] = {}
        if provider_name not in self.settings["providers"]:
            self.settings["providers"][provider_name] = {}
        self.settings["providers"][provider_name]["access_token_env"] = access_token_env
        self.settings["providers"][provider_name]["api_endpoint"] = api_endpoint
        if folder_id is not None:
            self.settings["providers"][provider_name]["folder_id"] = folder_id
        self.save_settings()

    def add_language(self, language):
        """Добавляет новый язык в список доступных."""
        if "languages" not in self.settings:
            self.settings["languages"] = {"available": [language], "current": language}
        else:
            if language not in self.settings["languages"]["available"]:
                self.settings["languages"]["available"].append(language)
        self.save_settings()

    def edit_language(self, old_language, new_language):
        """Редактирует существующий язык."""
        if "languages" in self.settings:
            if old_language in self.settings["languages"]["available"]:
                index = self.settings["languages"]["available"].index(old_language)
                self.settings["languages"]["available"][index] = new_language

                if self.settings["languages"]["current"] == old_language:
                    self.settings["languages"]["current"] = new_language

                self.save_settings()

    def delete_language(self, language):
        """Удаляет язык из списка доступных."""
        if "languages" in self.settings:
            if language in self.settings["languages"]["available"]:
                self.settings["languages"]["available"].remove(language)

                if self.settings["languages"]["current"] == language:
                    self.settings["languages"]["current"] = (
                        self.settings["languages"]["available"][0]
                        if self.settings["languages"]["available"]
                        else "ru"
                    )

                self.save_settings()

    def get_system_prompt(self) -> str:
        prompt = self.settings.get("system_prompt", "")
        return prompt or "Ты профессиональный переводчик. Переведи текст на {language}."

    def set_system_prompt(self, prompt):
        self.settings["system_prompt"] = prompt
        self.save_settings()

    def get_settings_window_geometry(self):
        """Возвращает сохраненную геометрию окна настроек."""
        win = self.settings.get("settings_window", {})
        return (
            win.get("x", 100),
            win.get("y", 100),
            win.get("width", 400),
            win.get("height", 300),
        )

    def set_settings_window_geometry(self, x, y, width, height):
        """Сохраняет геометрию окна настроек."""
        self.settings["settings_window"] = {
            "x": x,
            "y": y,
            "width": width,
            "height": height,
        }
        self.save_settings()

    def get_font_settings(self):
        """Получает настройки шрифта."""
        appearance = self.settings.get("font", {})
        return {
            "font_family": appearance.get("family", "Arial"),
            "font_size": int(appearance.get("size", 12)),
        }

    def save_font_settings(self, font_family, font_size):
        """Сохраняет настройки шрифта."""
        if not isinstance(font_size, int):
            try:
                font_size = int(font_size)
            except (ValueError, TypeError):
                font_size = 12

        if "font" not in self.settings:
            self.settings["font"] = {}

        self.settings["font"].update({"family": font_family, "size": font_size})
        self.save_settings()

    def get_prompts(self):
        """Возвращает список доступных промптов и текущий промпт."""
        return (
            self.settings["prompts"]["available"],
            self.settings["prompts"]["current"],
        )

    def get_prompt_info(self, name=None):
        """Возвращает информацию о промпте по имени."""
        if not name and self.settings["prompts"]["current"]:
            return self.settings["prompts"]["current"]

        for prompt in self.settings["prompts"]["available"]:
            if prompt["name"] == name:
                return prompt
        return None

    def add_prompt(self, name, text):
        """Добавляет новый системный промпт."""
        prompt = {"name": name, "text": text}
        self.settings["prompts"]["available"].append(prompt)
        if not self.settings["prompts"]["current"]:
            self.settings["prompts"]["current"] = prompt
        self.save_settings()

    def edit_prompt(self, old_name, new_name, text):
        """Редактирует существующий системный промпт."""
        for prompt in self.settings["prompts"]["available"]:
            if prompt["name"] == old_name:
                prompt["name"] = new_name
                prompt["text"] = text
                if (
                    self.settings["prompts"]["current"]
                    and self.settings["prompts"]["current"]["name"] == old_name
                ):
                    self.settings["prompts"]["current"] = prompt
                break
        self.save_settings()

    def delete_prompt(self, name):
        """Удаляет системный промпт."""
        self.settings["prompts"]["available"] = [
            p for p in self.settings["prompts"]["available"] if p["name"] != name
        ]

        if (
            self.settings["prompts"]["current"]
            and self.settings["prompts"]["current"]["name"] == name
        ):
            if self.settings["prompts"]["available"]:
                self.settings["prompts"]["current"] = self.settings["prompts"][
                    "available"
                ][0]
            else:
                self.settings["prompts"]["current"] = None

        self.save_settings()

    def set_current_prompt(self, name):
        """Устанавливает текущий системный промпт."""
        for prompt in self.settings["prompts"]["available"]:
            if prompt["name"] == name:
                self.settings["prompts"]["current"] = prompt
                self.save_settings()
                break
