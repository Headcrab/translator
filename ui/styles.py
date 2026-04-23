"""Модуль содержит стили для UI компонентов."""

LIGHT_STYLE = """
QDialog, QMainWindow, QWidget {
    background-color: #f4f7fb;
    color: #111827;
}

QMenuBar {
    background-color: #fafafa;
    color: #111827;
}

QMenuBar::item {
    background-color: #fafafa;
    color: #111827;
}

QMenuBar::item:selected {
    background-color: #f3f4f6;
}

QMenu {
    background-color: #ffffff;
    color: #111827;
    border: 1px solid #dbe4f0;
    border-radius: 8px;
}

QMenu::item:selected {
    background-color: #eef2ff;
}

QStatusBar {
    background-color: #fafafa;
    color: #111827;
}

/* native title bars are not stylable; keep placeholder for consistency */
QTitleBar {
    background-color: #fafafa;
    color: #111827;
}

QGroupBox {
    border: 1px solid transparent;
    border-radius: 14px;
    margin-top: 12px;
    padding: 8px 0 0 0;
    background-color: rgba(255, 255, 255, 0.55);
}

QGroupBox::title {
    subcontrol-origin: margin;
    left: 0px;
    padding: 0 0 6px 0;
    color: #374151;
    font-weight: 600;
}

QPushButton {
    background-color: #2563eb;
    color: #ffffff;
    border: none;
    padding: 8px 14px;
    border-radius: 6px;
    min-width: 100px;
}

QPushButton:hover {
    background-color: #1d4ed8;
}

QPushButton:pressed {
    background-color: #1e40af;
}

/* secondary buttons can be styled via objectName if needed */

QPushButton#refresh_models_button {
    background-color: #eef4ff;
    border: none;
    min-width: 24px;
    padding: 4px;
}

QPushButton#add_api_key_button {
    background-color: #eef4ff;
    border: none;
    min-width: 24px;
    padding: 4px;
    font-weight: 700;
}

QPushButton#refresh_models_button:hover {
    background-color: #dce9ff;
}

QPushButton#add_api_key_button:hover {
    background-color: #dce9ff;
}

QPushButton#refresh_models_button:pressed {
    background-color: #c8dbff;
}

QPushButton#add_api_key_button:pressed {
    background-color: #c8dbff;
}

QComboBox {
    padding: 4px 28px 4px 8px;
    background-color: rgba(255, 255, 255, 0.92);
    color: #111827;
    border: 1px solid #d6dfeb;
    border-radius: 8px;
}

QComboBox::drop-down {
    subcontrol-origin: padding;
    subcontrol-position: right center;
    width: 24px;
    border-left: 1px solid #e3ebf5;
}

QComboBox::down-arrow {
    image: url(:/icons/down_arrow_black.svg);
    width: 14px;
    height: 14px;
}

QComboBox QAbstractItemView {
    background-color: #ffffff;
    color: #111827;
    border: 1px solid #d6dfeb;
    border-radius: 8px;
    selection-background-color: #2563eb;
    selection-color: #ffffff;
}

QTextEdit, QLineEdit {
    border: 1px solid #d6dfeb;
    border-radius: 10px;
    padding: 7px 9px;
    background-color: rgba(255, 255, 255, 0.96);
    color: #111827;
}

QTextEdit:focus, QLineEdit:focus {
    border-color: #2563eb;
}

QLineEdit::placeholder, QTextEdit[placeholderText]::placeholder {
    color: #9ca3af;
}

QCheckBox {
    spacing: 8px;
    color: #111827;
}

QCheckBox::indicator {
    width: 18px;
    height: 18px;
}

QCheckBox::indicator:unchecked {
    border: 2px solid #e5e7eb;
    border-radius: 4px;
    background-color: #ffffff;
}

QCheckBox::indicator:checked {
    border: 2px solid #2563eb;
    border-radius: 4px;
    background-color: #2563eb;
}

QLabel {
    color: #111827;
}

QListWidget {
    background-color: rgba(255, 255, 255, 0.92);
    color: #111827;
    border: 1px solid #d6dfeb;
    border-radius: 10px;
    padding: 4px;
}

QListWidget::item:hover {
    background-color: #f3f4f6;
}

QListWidget::item:selected {
    background-color: #2563eb;
    color: #ffffff;
}

QToolTip {
    background-color: #111827;
    color: #ffffff;
    border: 1px solid #111827;
    padding: 4px 8px;
    border-radius: 6px;
}

QProgressBar {
    border: none;
    border-radius: 6px;
    background-color: #dde7f5;
    text-align: center;
}

QProgressBar::chunk {
    background-color: #2563eb;
    margin: 0.5px;
}

QScrollBar:vertical {
    background-color: #fafafa;
    width: 12px;
    margin: 0px;
}

QScrollBar::handle:vertical {
    background-color: #d1d5db;
    border-radius: 6px;
    min-height: 20px;
}

QScrollBar::handle:vertical:hover {
    background-color: #9ca3af;
}

QScrollBar::add-line:vertical,
QScrollBar::sub-line:vertical {
    height: 0px;
}

QScrollBar::add-page:vertical,
QScrollBar::sub-page:vertical {
    background-color: #fafafa;
}
"""

DARK_STYLE = """
QDialog, QMainWindow, QWidget {
    background-color: #182233;
    color: #f9fafb;
}

QMenuBar {
    background-color: #121b2b;
    color: #f9fafb;
}

QMenuBar::item {
    background-color: #121b2b;
    color: #f9fafb;
}

QMenuBar::item:selected {
    background-color: #374151;
}

QMenu {
    background-color: #121b2b;
    color: #f9fafb;
    border: 1px solid #324158;
    border-radius: 8px;
}

QMenu::item:selected {
    background-color: #1f2937;
}

QStatusBar {
    background-color: #121b2b;
    color: #f9fafb;
}

QTitleBar {
    background-color: #121b2b;
    color: #f9fafb;
}

QGroupBox {
    border: 1px solid transparent;
    border-radius: 14px;
    margin-top: 12px;
    padding: 8px 0 0 0;
    background-color: rgba(31, 41, 55, 0.35);
    color: #f9fafb;
}

QGroupBox::title {
    subcontrol-origin: margin;
    left: 0px;
    padding: 0 0 6px 0;
    color: #f9fafb;
    font-weight: 600;
}

QPushButton {
    background-color: #3b82f6;
    color: #ffffff;
    border: none;
    padding: 8px 14px;
    border-radius: 6px;
    min-width: 100px;
}

QPushButton:hover {
    background-color: #2563eb;
}

QPushButton:pressed {
    background-color: #1d4ed8;
}

/* secondary buttons can be styled via objectName if needed */

QPushButton#refresh_models_button {
    background-color: #22314a;
    border: none;
    min-width: 24px;
    padding: 4px;
}

QPushButton#add_api_key_button {
    background-color: #22314a;
    border: none;
    min-width: 24px;
    padding: 4px;
    font-weight: 700;
}

QPushButton#refresh_models_button:hover {
    background-color: #2b4061;
}

QPushButton#add_api_key_button:hover {
    background-color: #2b4061;
}

QPushButton#refresh_models_button:pressed {
    background-color: #365079;
}

QPushButton#add_api_key_button:pressed {
    background-color: #365079;
}

QComboBox {
    padding: 4px 28px 4px 8px;
    background-color: #1d2a3d;
    color: #f9fafb;
    border: 1px solid #304159;
    border-radius: 8px;
}

QComboBox::drop-down {
    subcontrol-origin: padding;
    subcontrol-position: right center;
    width: 24px;
    border-left: 1px solid #304159;
}

QComboBox::down-arrow {
    image: url(:/icons/down_arrow_white.svg);
    width: 14px;
    height: 14px;
}

QComboBox QAbstractItemView {
    background-color: #121b2b;
    color: #f9fafb;
    border: 1px solid #304159;
    border-radius: 8px;
    selection-background-color: #3b82f6;
    selection-color: #ffffff;
}

QTextEdit, QLineEdit {
    border: 1px solid #304159;
    border-radius: 10px;
    padding: 7px 9px;
    background-color: #1c2738;
    color: #f9fafb;
}

QTextEdit:focus, QLineEdit:focus {
    border-color: #3b82f6;
}

QLineEdit::placeholder, QTextEdit[placeholderText]::placeholder {
    color: #9ca3af;
}

QCheckBox {
    spacing: 8px;
    color: #f9fafb;
}

QCheckBox::indicator {
    width: 18px;
    height: 18px;
}

QCheckBox::indicator:unchecked {
    border: 2px solid #374151;
    border-radius: 4px;
    background-color: #1f2937;
}

QCheckBox::indicator:checked {
    border: 2px solid #3b82f6;
    border-radius: 4px;
    background-color: #3b82f6;
}

QLabel {
    color: #f9fafb;
}

/* layouts are not stylable in Qt; removed */

QScrollArea {
    background-color: transparent;
    border: none;
    color: #f9fafb;
}

QScrollBar:vertical {
    background-color: #111827;
    width: 12px;
    margin: 0px;
}

QScrollBar::handle:vertical {
    background-color: #4b5563;
    border-radius: 6px;
    min-height: 20px;
}

QScrollBar::handle:vertical:hover {
    background-color: #6b7280;
}

QScrollBar::add-line:vertical,
QScrollBar::sub-line:vertical {
    height: 0px;
}

QScrollBar::add-page:vertical,
QScrollBar::sub-page:vertical {
    background-color: #111827;
}

QListWidget {
    background-color: #1c2738;
    color: #f9fafb;
    border: 1px solid #304159;
    border-radius: 10px;
    padding: 4px;
}

QListWidget::item:hover {
    background-color: #374151;
}

QListWidget::item:selected {
    background-color: #3b82f6;
    color: #ffffff;
}

QToolTip {
    background-color: #121b2b;
    color: #f9fafb;
    border: 1px solid #304159;
    padding: 4px 8px;
    border-radius: 6px;
}

QProgressBar {
    border: none;
    border-radius: 6px;
    background-color: #24334b;
    text-align: center;
}

QProgressBar::chunk {
    background-color: #3b82f6;
    margin: 0.5px;
}
"""

TOOL_BUTTON_LIGHT_STYLE = """
QToolButton {
    background-color: transparent;
    border: 1px solid transparent;
    border-radius: 6px;
    padding: 4px;
}
QToolButton:hover {
    background-color: #f3f4f6;
    border-color: #e5e7eb;
}
QToolButton:pressed {
    background-color: #e5e7eb;
}
"""

TOOL_BUTTON_DARK_STYLE = """
QToolButton {
    background-color: transparent;
    border: 1px solid transparent;
    border-radius: 6px;
    padding: 4px;
}
QToolButton:hover {
    background-color: #374151;
    border-color: #4b5563;
}
QToolButton:pressed {
    background-color: #4b5563;
}
"""

COPY_BUTTON_LIGHT_STYLE = """
QToolButton#copy_button { 
    background-color: rgba(255, 255, 255, 0.9);
    border: none;
    border-radius: 6px;
}
QToolButton#copy_button:hover { 
    background-color: #eef4ff;
}
QToolButton#copy_button:pressed { 
    background-color: #e5e7eb;
}

QToolButton#cancel_button {
    background-color: transparent;
    border: none;
    padding: 0px;
}
QToolButton#cancel_button:hover {
    background-color: #f3f4f6;
    border-radius: 4px;
}
"""

COPY_BUTTON_DARK_STYLE = """
QToolButton#copy_button { 
    background-color: rgba(18, 27, 43, 0.9);
    border: none;
    border-radius: 6px;
}
QToolButton#copy_button:hover { 
    background-color: #24354f;
}
QToolButton#copy_button:pressed { 
    background-color: #4b5563;
}

QToolButton#cancel_button {
    background-color: transparent;
    border: none;
    padding: 0px;
}
QToolButton#cancel_button:hover {
    background-color: #374151;
    border-radius: 4px;
}
"""


def get_style(theme_mode="system"):
    """Возвращает стиль в зависимости от выбранной темы.

    Args:
        theme_mode: Режим темы ('light', 'dark' или 'system')

    Returns:
        str: Строка со стилями для выбранной темы
    """
    import darkdetect

    # Определяем реальный режим темы
    if theme_mode == "system":
        is_dark = darkdetect.isDark()
    else:
        is_dark = theme_mode == "dark"

    # Выбираем соответствующие стили
    main_style = DARK_STYLE if is_dark else LIGHT_STYLE
    tool_button_style = TOOL_BUTTON_DARK_STYLE if is_dark else TOOL_BUTTON_LIGHT_STYLE
    copy_button_style = COPY_BUTTON_DARK_STYLE if is_dark else COPY_BUTTON_LIGHT_STYLE

    return main_style + "\n" + tool_button_style + "\n" + copy_button_style


def get_tab_style(theme_mode: str) -> str:
    """Возвращает стили для вкладок в зависимости от темы"""
    import darkdetect

    resolved_theme = theme_mode
    if theme_mode == "system":
        resolved_theme = "dark" if darkdetect.isDark() else "light"

    if resolved_theme == "dark":
        return """
            QTabWidget::pane {
                border: none;
                background: transparent;
            }
            QTabWidget::tab-bar {
                left: 0px;
            }
            QTabBar::tab {
                background: #1d2a3d;
                color: #d7deea;
                padding: 8px 14px;
                margin-right: 6px;
                border: none;
                border-radius: 8px;
            }
            QTabBar::tab:selected {
                background: #2b3d59;
                color: #fff;
            }
            QTabBar::tab:hover:!selected {
                background: #23324a;
            }
        """
    elif resolved_theme == "light":
        return """
            QTabWidget::pane {
                border: none;
                background: transparent;
            }
            QTabWidget::tab-bar {
                left: 0px;
            }
            QTabBar::tab {
                background: #e8eef7;
                color: #415066;
                padding: 8px 14px;
                margin-right: 6px;
                border: none;
                border-radius: 8px;
            }
            QTabBar::tab:selected {
                background: #ffffff;
                color: #111827;
            }
            QTabBar::tab:hover:!selected {
                background: #dde7f5;
            }
        """
    else:
        return """
            QTabWidget::tab-bar {
                left: 5px;
            }
            QTabBar::tab {
                padding: 8px 12px;
                margin-right: 2px;
            }
        """


def get_styles():
    return ""  # Оставляем пустую строку, так как стили уже определены в темах
