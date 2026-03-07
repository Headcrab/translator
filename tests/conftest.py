import pytest

from settings_manager import SettingsManager


@pytest.fixture
def isolated_settings(tmp_path, monkeypatch):
    settings_path = tmp_path / "settings.json"
    monkeypatch.setenv(SettingsManager.SETTINGS_FILE_ENV_VAR, str(settings_path))
    SettingsManager.reset_instance()
    manager = SettingsManager()
    yield manager, settings_path
    SettingsManager.reset_instance()
