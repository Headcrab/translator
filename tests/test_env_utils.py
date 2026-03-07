import os

from env_utils import load_env_files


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
