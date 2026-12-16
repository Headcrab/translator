<p align="center"><img src="native-common/assets/icon.png" width="80" height="80" alt=""></p>
<h1 align="center">Translator Rust</h1>
<p align="center"><a href="README.md">English</a> · <a href="README.ru.md">Русский</a> · <strong>简体中文</strong></p>

在其他应用中选中文字，按 **Ctrl+Shift+T** 即可将原文带入编辑器。你可以先检查、删改内容，**只有执行“翻译”操作后，原文才会发送给所选模型。**

## 下载 0.2.0

| 平台 | 下载 | 解压后 |
| --- | --- | --- |
| macOS 11 及以上 · Apple 芯片 | [macOS ZIP](https://github.com/Headcrab/translator/releases/download/v0.2.0/Translator-Rust-0.2.0-macOS-Apple-Silicon.zip) | 将 `Translator Rust.app` 移入“应用程序”文件夹。 |
| Windows 10/11 · x64 | [Windows ZIP](https://github.com/Headcrab/translator/releases/download/v0.2.0/Translator-Rust-0.2.0-Windows-x64.zip) | 打开解压目录中的 `Translator Rust.exe`。 |
| Linux · x64 | [Linux tar.gz](https://github.com/Headcrab/translator/releases/download/v0.2.0/Translator-Rust-0.2.0-Linux-x64.tar.gz) | 运行 `./translator-gtk`。需要 GTK 3.24 和 glibc 2.39 或更高版本。 |

[发行说明](https://github.com/Headcrab/translator/releases/tag/v0.2.0) · [SHA-256 校验值](https://github.com/Headcrab/translator/releases/download/v0.2.0/SHA256SUMS) · [测试报告（俄文）](QA.md)

macOS 版采用本地临时签名（ad hoc），未经 Apple 公证。Windows 版未签名。如果系统阻止启动，建议从源码构建，不要关闭系统安全检查。Linux 界面已在 X11 环境中测试。macOS 和 Windows 软件包已做静态检查，尚未在对应系统上运行图形界面。

![Linux 版离线演示：左侧为英文原文，右侧为俄文译文](docs/translator-linux.png)

*Linux 离线演示。当前界面为俄语，下文保留了关键按钮的俄文名称，方便对照。*

## 无需 API 密钥即可体验

按平台选择一条命令。Windows 和 Linux 用户请先在可执行文件所在的目录中打开终端。

| 平台 | 命令 |
| --- | --- |
| macOS · 终端 | `"/Applications/Translator Rust.app/Contents/MacOS/translator-rs" --demo` |
| Windows · PowerShell | `& '.\Translator Rust.exe' --demo` |
| Linux · 终端 | `./translator-gtk --demo` |

保留示例原文和目标语言 **Русский**（俄语），点击 **Перевести**（翻译）。演示模式只展示这一组内置示例，不联网，也不修改个人配置。要翻译自己的文本，请退出应用，重新启动时不加 `--demo`。

## 第一次翻译

1. 打开 **Настройки → Модели**（设置 → 模型），添加或编辑模型。选择服务商，输入你的账号有权使用的模型 ID，也可以从模型列表中选择。
2. 在 **API-ключ** 字段输入密钥，或设置服务商对应的环境变量，例如 `OPENAI_API_KEY`。使用 Yandex 时还需填写 Folder ID。点击 **Сохранить**（保存）。
3. 粘贴原文或用快捷键导入选中的文字，选择目标语言、提示词和模型。要翻译为简体中文，请在 **Настройки → Языки**（设置 → 语言）中添加“简体中文”，保存后在主窗口选中它。
4. 点击 **Перевести**（翻译）。如果模型支持流式输出且已开启该选项，译文会逐步显示。点击 **Копировать**（复制）将译文复制到剪贴板。

**服务商：** OpenAI、Anthropic、Google、OpenRouter、Groq、DeepSeek、Mistral、xAI、Together、Perplexity、Yandex、Cerebras 和 Nebius。服务商可能按请求计费。内置列表仅供参考，具体可用的模型取决于你的账号权限和服务商当前提供的模型。

**本地模型：** 如果电脑上已有兼容 OpenAI API 的服务，请选择 `Custom`，填写模型 ID 和服务地址，例如 `http://127.0.0.1:8000/v1`。若本机服务允许匿名访问，则无需密钥。安装包不包含模型服务端。

## 快捷键

| 操作 | macOS | Windows / Linux |
| --- | --- | --- |
| 导入选中文字（默认） | Control+Shift+T | Ctrl+Shift+T |
| 翻译 | ⌘ Return | Ctrl+Enter |
| 取消当前请求 | Esc | Esc |
| 复制译文并隐藏窗口 | ⇧⌘Y | Ctrl+Shift+Y |
| 打开设置 | ⌘ , | Ctrl+, |

**无法导入选中的文字？** 在 macOS 上检查 Translator Rust 的“辅助功能”权限。Linux 全局快捷键需要 X11，在 Wayland 下请手动粘贴。如果快捷键已被其他应用占用，可在设置中更换。

**模型不可用？** 检查密钥，刷新服务商的模型列表，或手动输入有效的模型 ID。一个服务商下的所有模型共用同一套连接设置。

## 隐私与配置迁移

- 翻译时，原文和提示词会发往所选服务器。批准自定义连接前请核对目标地址。不要将机密内容发给未经授权的服务。
- 在设置中填写的密钥以**明文**保存在本地 `.env` 文件中，不会存入系统钥匙串。请勿分享该文件。导出的 JSON 不含其中的密钥，但包含提示词和 API 地址，分享前请检查。
- 从 0.1.0 升级前请先退出旧版。Rust 版的配置格式不变。要迁移 Python 版的设置，请打开 **Настройки → Профиль**（设置 → 配置），导入 `settings.json` 并保存。导入操作不会复制同目录下的 `.env`。

<details>
<summary>配置目录与自定义路径</summary>

| 平台 | <code>settings.json</code> 默认所在目录 |
| --- | --- |
| macOS | `~/Library/Application Support/LLMTranslatorRust/` |
| Windows | `%APPDATA%\LLMTranslatorRust` |
| Linux | `~/.config/llm_translator_rust/` 或 `$XDG_CONFIG_HOME/llm_translator_rust/` |

可将 `LLM_TRANSLATOR_SETTINGS_FILE` 设为 JSON 文件的绝对路径。请从可信目录启动应用，因为它可能会读取本地的 `.env`，首次运行时还可能读取旧版的 `settings.json`。

</details>

## 从源码构建

安装稳定版 Rust，在仓库根目录执行与你的操作系统对应的命令。三个原生界面共用同一个 [Rust 核心库](native-common)。

| 界面 | 构建环境 | 命令 |
| --- | --- | --- |
| [AppKit](native-mac/README.md) | Xcode Command Line Tools | `bash native-mac/scripts/package-macos.sh` |
| [Win32](native-win/README.md) | Rust MSVC、Visual Studio C++ Build Tools、Windows SDK | `cargo build --release --locked --manifest-path native-win/Cargo.toml` |
| [GTK 3](native-linux) | C 编译工具链、pkg-config、GTK 3 开发包 | `cargo build --release --locked --manifest-path native-linux/Cargo.toml` |

运行核心库测试：`cargo test --locked --manifest-path native-common/Cargo.toml`。反馈问题时，请注明操作系统、**О программе**（关于）中的应用版本和复现步骤，删去密钥和私人内容。

[反馈问题](https://github.com/Headcrab/translator/issues) · [原 Python/Qt 版说明（俄文）](docs/README.python.ru.md) · [MIT 许可证](LICENSE)
