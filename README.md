<p align="center"><img src="native-common/assets/icon.png" width="80" height="80" alt=""></p>
<h1 align="center">Translator Rust</h1>
<p align="center"><strong>English</strong> · <a href="README.ru.md">Русский</a> · <a href="README.zh-CN.md">简体中文</a></p>

Select text in another app, press **Ctrl+Shift+T**, then check the text before sending it to the model you choose. The shortcut fills the editor. **Only Translate sends the text.**

## Download 0.2.0

| Platform | Download | After extracting |
| --- | --- | --- |
| macOS 11+ · Apple Silicon | [macOS ZIP](https://github.com/Headcrab/translator/releases/download/v0.2.0/Translator-Rust-0.2.0-macOS-Apple-Silicon.zip) | Move `Translator Rust.app` to Applications. |
| Windows 10/11 · x64 | [Windows ZIP](https://github.com/Headcrab/translator/releases/download/v0.2.0/Translator-Rust-0.2.0-Windows-x64.zip) | Open `Translator Rust.exe` in the extracted folder. |
| Linux · x64 | [Linux tar.gz](https://github.com/Headcrab/translator/releases/download/v0.2.0/Translator-Rust-0.2.0-Linux-x64.tar.gz) | Run `./translator-gtk` with GTK 3.24 and glibc 2.39 or later. |

[Release notes](https://github.com/Headcrab/translator/releases/tag/v0.2.0) · [SHA-256 checksums](https://github.com/Headcrab/translator/releases/download/v0.2.0/SHA256SUMS) · [Test report (RU)](QA.md)

The macOS app is ad hoc signed, not notarized by Apple. The Windows app is unsigned. If your OS blocks a package, build from source rather than disabling security checks. The Linux interface was tested under X11. The macOS and Windows packages were checked without running their GUIs on those systems.

![The Linux app translating an English sample into Russian, with the source and result side by side](docs/translator-linux.png)

*Offline demo on Linux. The app interface is in Russian; this guide pairs key actions with their on-screen labels.*

## Try it without an API key

Use the command for your platform. On Windows and Linux, open a terminal in the folder containing the executable.

| Platform | Command |
| --- | --- |
| macOS · Terminal | `"/Applications/Translator Rust.app/Contents/MacOS/translator-rs" --demo` |
| Windows · PowerShell | `& '.\Translator Rust.exe' --demo` |
| Linux · Terminal | `./translator-gtk --demo` |

Keep the sample and **Русский** selected. Click **Перевести** (Translate). The demo plays back one built-in example without network access or changes to your profile. Quit and reopen without `--demo` to translate your own text.

## Your first translation

1. Open **Настройки → Модели** (Settings → Models). Add or edit a model. Choose a provider and enter a model ID your account can use, or select one from its catalog.
2. Enter your key in the **API-ключ** field or set the provider’s environment variable, such as `OPENAI_API_KEY`. For Yandex, enter the Folder ID too. Choose **Сохранить** (Save).
3. Paste your text or capture a selection. Pick the target language, prompt and model. To add a language, open **Настройки → Языки** (Languages).
4. Click **Перевести**. If streaming is enabled and supported, the translation appears as it is generated. Click **Копировать** to copy the translation.

**Providers:** OpenAI, Anthropic, Google, OpenRouter, Groq, DeepSeek, Mistral, xAI, Together, Perplexity, Yandex, Cerebras and Nebius. Calls may incur provider charges. The bundled list is a starting point, not a guarantee of access to a specific model.

**Local models:** Already running an OpenAI-compatible server? Select `Custom` and enter its model ID and endpoint, for example `http://127.0.0.1:8000/v1`. An anonymous local server needs no key. The app does not bundle a model server.

## Keyboard shortcuts

| Action | macOS | Windows / Linux |
| --- | --- | --- |
| Capture selection (default) | Control+Shift+T | Ctrl+Shift+T |
| Translate | ⌘ Return | Ctrl+Enter |
| Cancel a running request | Esc | Esc |
| Copy result and hide | ⇧⌘Y | Ctrl+Shift+Y |
| Settings | ⌘ , | Ctrl+, |

**No selection?** On macOS, check Accessibility permission for Translator Rust. Linux global capture requires X11; on Wayland, paste manually. If another app owns the shortcut, change it in settings.

**Model unavailable?** Check the key, refresh the provider catalog or type a valid ID. All models from one provider share the same connection settings.

## Privacy and profiles

- A translation sends the text and prompt to the selected endpoint. Verify the destination before approving a custom connection. Don’t send confidential text to an unapproved service.
- Keys saved in settings go to a local **plain-text** `.env` file, not the operating system’s keychain. Keep it private. JSON exports omit those keys but include prompts and API addresses. Review them before sharing.
- Quit 0.1.0 before upgrading. The Rust profile format is unchanged. To import a Python profile, use **Настройки → Профиль** (Profile), select `settings.json`, then save. Import does not copy an adjacent `.env`.

<details>
<summary>Profile locations and custom paths</summary>

| Platform | Default folder for <code>settings.json</code> |
| --- | --- |
| macOS | `~/Library/Application Support/LLMTranslatorRust/` |
| Windows | `%APPDATA%\LLMTranslatorRust` |
| Linux | `~/.config/llm_translator_rust/` or `$XDG_CONFIG_HOME/llm_translator_rust/` |

Set `LLM_TRANSLATOR_SETTINGS_FILE` to an absolute JSON path to override the location. Launch from a trusted folder: the app can load an existing local `.env` and, on first run, a legacy `settings.json`.

</details>

## Build from source

Use stable Rust and run the command for your OS from the repository root. Each native app uses the same [Rust core](native-common).

| Interface | Prerequisites | Command |
| --- | --- | --- |
| [AppKit](native-mac/README.md) | Xcode Command Line Tools | `bash native-mac/scripts/package-macos.sh` |
| [Win32](native-win/README.md) | Rust MSVC, Visual Studio C++ Build Tools, Windows SDK | `cargo build --release --locked --manifest-path native-win/Cargo.toml` |
| [GTK 3](native-linux) | C toolchain, pkg-config, GTK 3 development files | `cargo build --release --locked --manifest-path native-linux/Cargo.toml` |

Test the core: `cargo test --locked --manifest-path native-common/Cargo.toml`. To report a problem, include your OS, app version from **О программе** (About) and steps to reproduce, but no keys or private text.

[Report an issue](https://github.com/Headcrab/translator/issues) · [Original Python/Qt guide (RU)](docs/README.python.ru.md) · [MIT license](LICENSE)
