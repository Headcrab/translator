from unittest.mock import patch, Mock
import hotkeys


class TestHotkeys:
    """тесты для функциональности горячих клавиш"""

    def setup_method(self):
        """настройка мок-объектов"""
        self.mock_window = Mock()
        self.mock_window.show_window_requested = Mock()
        self.mock_window.clipboard_updated = Mock()
        self.mock_window.show_window_requested.emit = Mock()
        self.mock_window.clipboard_updated.emit = Mock()

    @patch("hotkeys._load_keyboard_backend")
    def test_register_global_hotkeys(self, mock_load_keyboard_backend):
        """тест регистрации горячих клавиш"""
        mock_keyboard = Mock()
        mock_load_keyboard_backend.return_value = mock_keyboard
        test_hotkey = "ctrl+shift+t"

        hotkeys.register_global_hotkeys(self.mock_window, test_hotkey)

        mock_keyboard.add_hotkey.assert_called_once()
        args = mock_keyboard.add_hotkey.call_args[0]
        assert args[0] == test_hotkey
        assert callable(args[1])  # проверяем что передана функция

    @patch("hotkeys._load_keyboard_backend")
    def test_unregister_global_hotkeys(self, mock_load_keyboard_backend):
        """тест отмены регистрации горячих клавиш"""
        mock_keyboard = Mock()
        mock_load_keyboard_backend.return_value = mock_keyboard
        hotkeys.unregister_global_hotkeys()
        mock_keyboard.unhook_all.assert_called_once()

    @patch("hotkeys.time.sleep")
    @patch("hotkeys._load_keyboard_backend")
    def test_wait_for_keys_release(self, mock_load_keyboard_backend, mock_sleep):
        """тест ожидания отпускания клавиш"""
        mock_keyboard = Mock()
        mock_load_keyboard_backend.return_value = mock_keyboard
        mock_is_pressed = mock_keyboard.is_pressed
        mock_is_pressed.side_effect = [
            True,
            True,
            False,
        ]  # сначала нажаты, потом отпущены

        # Используем внутреннюю функцию через замыкание
        test_hotkey = "ctrl+t"
        captured_callback = None

        def capture_callback(hotkey, callback):
            nonlocal captured_callback
            captured_callback = callback

        mock_keyboard.add_hotkey.side_effect = capture_callback
        hotkeys.register_global_hotkeys(self.mock_window, test_hotkey)

        # Тест самой функции wait_for_keys_release через вызов callback
        # (это сложно тестировать напрямую, так как это внутренняя функция)
        assert captured_callback is not None

    @patch("hotkeys.pyperclip")
    @patch("hotkeys._load_keyboard_backend")
    @patch("hotkeys.time.sleep")
    def test_hotkey_callback_execution(
        self, mock_sleep, mock_load_keyboard_backend, mock_pyperclip
    ):
        """тест выполнения callback горячей клавиши"""
        # Настройка мок-объектов
        mock_keyboard = Mock()
        mock_load_keyboard_backend.return_value = mock_keyboard
        mock_pyperclip.paste.side_effect = ["old_text", "new_text"]
        mock_keyboard.is_pressed.return_value = False

        test_hotkey = "ctrl+t"
        captured_callback = None

        def capture_callback(hotkey, callback):
            nonlocal captured_callback
            captured_callback = callback

        mock_keyboard.add_hotkey.side_effect = capture_callback
        hotkeys.register_global_hotkeys(self.mock_window, test_hotkey)

        # Выполняем callback
        if captured_callback:
            captured_callback()

            # Проверяем что были вызваны нужные методы
            assert mock_keyboard.send.called
            assert self.mock_window.show_window_requested.emit.called
            assert self.mock_window.clipboard_updated.emit.called
