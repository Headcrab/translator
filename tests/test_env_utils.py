import os

import pytest

from env_utils import load_env_files, set_env_value


class TestEnvUtils:
    def test_load_env_file_sets_missing_values(self, tmp_path, monkeypatch):
        env_path = tmp_path / ".env"
        env_path.write_text(
            'OPENAI_API_KEY=test-key\nYANDEX_API_KEY="quoted-value"\n',
            encoding="utf-8",
        )

        monkeypatch.delenv("OPENAI_API_KEY", raising=False)
        monkeypatch.delenv("YANDEX_API_KEY", raising=False)

        loaded_files = load_env_files([str(env_path)])

        assert loaded_files == [os.path.abspath(env_path)]
        assert os.environ["OPENAI_API_KEY"] == "test-key"
        assert os.environ["YANDEX_API_KEY"] == "quoted-value"

    def test_load_env_file_does_not_override_existing_env(self, tmp_path, monkeypatch):
        env_path = tmp_path / ".env"
        env_path.write_text("OPENAI_API_KEY=from-dotenv\n", encoding="utf-8")

        monkeypatch.setenv("OPENAI_API_KEY", "from-env")

        load_env_files([str(env_path)])

        assert os.environ["OPENAI_API_KEY"] == "from-env"

    def test_set_env_value_creates_file_and_sets_current_environment(
        self, tmp_path, monkeypatch
    ):
        env_path = tmp_path / ".env"
        monkeypatch.delenv("OPENAI_API_KEY", raising=False)

        saved_path = set_env_value(
            "OPENAI_API_KEY", "secret value #1", env_path=str(env_path)
        )

        assert saved_path == os.path.abspath(env_path)
        assert os.environ["OPENAI_API_KEY"] == "secret value #1"

        monkeypatch.delenv("OPENAI_API_KEY", raising=False)
        load_env_files([str(env_path)])

        assert os.environ["OPENAI_API_KEY"] == "secret value #1"

    def test_set_env_value_updates_existing_key(self, tmp_path, monkeypatch):
        env_path = tmp_path / ".env"
        env_path.write_text(
            "# comment\nOTHER_KEY=1\nOPENAI_API_KEY=old\n", encoding="utf-8"
        )
        monkeypatch.delenv("OPENAI_API_KEY", raising=False)

        set_env_value("OPENAI_API_KEY", "new-token", env_path=str(env_path))

        saved_env = env_path.read_text(encoding="utf-8")
        assert saved_env.count("OPENAI_API_KEY=") == 1
        assert "OTHER_KEY=1" in saved_env
        assert "OPENAI_API_KEY=new-token" in saved_env
        assert os.environ["OPENAI_API_KEY"] == "new-token"

    def test_set_env_value_rejects_invalid_key(self, tmp_path):
        with pytest.raises(ValueError):
            set_env_value("OPENAI API KEY", "token", env_path=str(tmp_path / ".env"))
