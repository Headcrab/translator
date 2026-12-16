use crate::{widgets::*, Action, Delegate};
use objc2::{rc::Retained as R, runtime::ProtocolObject, MainThreadOnly};
use objc2_app_kit::*;
use objc2_foundation::NSRange;
use translator_native::{config::Settings, Controller, NAME};

pub(super) enum Effect {
    NoChange,
    Hide,
    Persist,
}

pub(super) struct MainWindow {
    pub window: R<NSWindow>,
    language: R<NSPopUpButton>,
    model: R<NSPopUpButton>,
    prompt: R<NSPopUpButton>,
    source: R<NSTextView>,
    output: R<NSTextView>,
    source_count: R<NSTextField>,
    output_count: R<NSTextField>,
    status_label: R<NSTextField>,
    spinner: R<NSProgressIndicator>,
    translate: R<NSButton>,
    copy: R<NSButton>,
    copy_hide: R<NSButton>,
    clear: R<NSButton>,
    add_key: R<NSButton>,
    last_text: String,
    busy: bool,
}

fn pane(
    d: &Delegate,
    split: &NSSplitView,
    is_source: bool,
    action: &NSButton,
) -> (R<NSTextView>, R<NSTextField>) {
    let size = split.bounds().size;
    let w = (size.width - split.dividerThickness()) / 2.;
    let pane = NSView::initWithFrame(
        NSView::alloc(d.mtm()),
        rect(
            if is_source {
                0.
            } else {
                w + split.dividerThickness()
            },
            0.,
            w,
            size.height,
        ),
    );
    split.addSubview(&pane);
    let title = if is_source {
        "Исходный текст"
    } else {
        "Перевод"
    };
    let pad = if is_source { 0. } else { 13. };
    let inner = w - 13.;
    heading(&pane, title, pad + 2., 6., 136.);
    let count = caption(
        &pane,
        "0 симв.",
        pad + 2.,
        size.height - 22.,
        inner - 4.,
        BOTTOM | WIDTH,
    );
    let label = if is_source {
        "Вставить из буфера"
    } else {
        "Скопировать перевод"
    };
    let sym = if is_source {
        "doc.on.clipboard"
    } else {
        "doc.on.doc"
    };
    if let Some(img) =
        NSImage::imageWithSystemSymbolName_accessibilityDescription(&ns(sym), Some(&ns(label)))
    {
        action.setImage(Some(&img));
        action.setImagePosition(NSCellImagePosition::ImageLeft);
    }
    action.setToolTip(Some(&ns(label)));
    put(
        &pane,
        action,
        pad + inner - 122.,
        0.,
        126.,
        30.,
        TOP | RIGHT,
    );
    let edit = editor(
        &pane,
        title,
        rect(pad, 35., inner, size.height - 63.),
        is_source,
    );
    (edit, count)
}

impl MainWindow {
    pub fn new(d: &Delegate, c: &Controller) -> Self {
        let title = if c.demo {
            "Translator Rust · Демо без сети"
        } else {
            NAME
        };
        let window = window(d, title, &c.config.settings.window, (714., 428.));
        let parent = window.contentView().expect("AppKit content view");
        let size = parent.bounds().size;
        let (w, h) = (size.width, size.height);
        let lang = "Язык перевода";
        let profile = "Модель";
        let style = "Промпт";
        caption(&parent, lang, 21., 13., 138., TOP);
        caption(&parent, profile, 181., 13., w - 449., TOP | WIDTH);
        caption(&parent, style, w - 257., 13., 174., TOP | RIGHT);
        let language = popup(&parent, lang, 17., 31., 149., TOP);
        let model = popup(&parent, profile, 177., 31., w - 448., TOP | WIDTH);
        let prompt = popup(&parent, style, w - 261., 31., 187., TOP | RIGHT);
        for b in [&language, &model, &prompt] {
            bind(b, d, Action::Profile);
        }
        let prefs = button(d, "…", Action::Prefs);
        let description = ns("Настройки (⌘,)");
        if let Some(icon) = NSImage::imageWithSystemSymbolName_accessibilityDescription(
            &ns("gearshape"),
            Some(&description),
        ) {
            prefs.setImage(Some(&icon));
            prefs.setImagePosition(NSCellImagePosition::ImageOnly);
        }
        prefs.setToolTip(Some(&description));
        prefs.setAccessibilityLabel(Some(&description));
        put(&parent, &prefs, w - 63., 29., 48., 30., TOP | RIGHT);

        let split = NSSplitView::initWithFrame(NSSplitView::alloc(d.mtm()), Default::default());
        split.setVertical(true);
        split.setDividerStyle(NSSplitViewDividerStyle::Thin);
        put(&parent, &split, 20., 72., w - 40., h - 176., FILL);
        let paste = button(d, "Вставить", Action::Paste);
        let copy = button(d, "Копировать", Action::Copy);
        let (source, source_count) = pane(d, &split, true, &paste);
        let (output, output_count) = pane(d, &split, false, &copy);
        split.setDelegate(Some(ProtocolObject::from_ref(d)));
        split.adjustSubviews();
        source.setDelegate(Some(ProtocolObject::from_ref(d)));
        window.setInitialFirstResponder(Some(&source));

        let clear = button(d, "Очистить", Action::Clear);
        put(&parent, &clear, 14., h - 94., 106., 32., BOTTOM);
        let add_key = button(d, "Добавить API-ключ…", Action::Prefs);
        put(&parent, &add_key, 121., h - 94., 175., 32., BOTTOM);
        let copy_hide = button(d, "Копировать и скрыть", Action::CopyHide);
        copy_hide.setToolTip(Some(&ns("Скопировать текст и скрыть окно (⇧⌘Y)")));
        put(
            &parent,
            &copy_hide,
            w - 345.,
            h - 94.,
            180.,
            32.,
            BOTTOM | RIGHT,
        );
        let translate = button(d, "Перевести", Action::Translate);
        translate.setKeyEquivalent(&ns("\r"));
        translate.setKeyEquivalentModifierMask(NSEventModifierFlags::Control);
        translate.setToolTip(Some(&ns("Перевести или остановить (⌘↩ / ⌃↩)")));
        put(
            &parent,
            &translate,
            w - 162.,
            h - 94.,
            147.,
            32.,
            BOTTOM | RIGHT,
        );
        let spinner = NSProgressIndicator::new(d.mtm());
        spinner.setStyle(NSProgressIndicatorStyle::Spinning);
        spinner.setControlSize(NSControlSize::Small);
        spinner.setDisplayedWhenStopped(false);
        put(&parent, &spinner, 20., h - 49., 16., 16., BOTTOM);
        let status_label = hint(&parent, "", 20., h - 50., w - 40., 44., BOTTOM | WIDTH);
        let mut result = Self {
            window,
            language,
            model,
            prompt,
            source,
            output,
            source_count,
            output_count,
            status_label,
            spinner,
            translate,
            copy,
            copy_hide,
            clear,
            add_key,
            last_text: String::new(),
            busy: false,
        };
        result.apply(c);
        result.set_source(&c.source);
        result.refresh(c, true);
        result
    }
    pub fn focus(&self) {
        self.window.makeFirstResponder(Some(&self.source));
    }
    pub fn has_marked_text(&self) -> bool {
        self.source.hasMarkedText()
    }
    pub fn set_source(&self, value: &str) {
        self.source.setString(&ns(value));
        self.source.setSelectedRange(NSRange::new(0, 0));
        self.source.scrollRangeToVisible(NSRange::new(0, 0));
        if let Some(undo) = self.source.undoManager() {
            undo.removeAllActions();
        }
        self.source_changed();
    }
    pub fn source_changed(&self) {
        let n = self.source.string().to_string().chars().count();
        self.source_count.setStringValue(&ns(&format!("{n} симв.")));
        self.clear
            .setEnabled(!self.busy && (n > 0 || !self.last_text.is_empty()));
    }
    pub fn enable_choices(&self, enabled: bool) {
        for b in [&self.language, &self.model, &self.prompt] {
            b.setEnabled(enabled && b.numberOfItems() > 0);
        }
        self.add_key.setEnabled(enabled);
    }
    fn api_button(&self, c: &Controller) {
        let missing = !c.demo
            && c.current_model().is_none_or(|m| {
                m.access_token.is_empty()
                    && !(m.provider.eq_ignore_ascii_case("custom")
                        && translator_native::llm::is_loopback(&m.api_endpoint))
            });
        self.add_key.setHidden(!missing);
    }
    pub fn apply(&self, c: &Controller) {
        let s = &c.config.settings;
        let language = s
            .languages
            .available
            .iter()
            .position(|l| l == &s.languages.current)
            .unwrap_or(0);
        let model = s
            .models
            .available
            .iter()
            .position(|v| Some(v) == s.current_model())
            .unwrap_or(0);
        let prompt = s
            .prompts
            .available
            .iter()
            .position(|v| Some(v) == s.current_prompt())
            .unwrap_or(0);
        items(&self.language, &s.languages.available, language);
        items(&self.model, model_labels(s), model);
        items(
            &self.prompt,
            s.prompts.available.iter().map(|v| v.name.as_str()),
            prompt,
        );
        let appearance = match s.theme.mode.as_str() {
            // SAFETY: immutable AppKit globals available on macOS 11+.
            "light" => NSAppearance::appearanceNamed(unsafe { NSAppearanceNameAqua }),
            "dark" => NSAppearance::appearanceNamed(unsafe { NSAppearanceNameDarkAqua }),
            _ => None,
        };
        NSApplication::sharedApplication(self.window.mtm()).setAppearance(appearance.as_deref());
        self.apply_font(s);
        self.api_button(c);
    }
    fn apply_font(&self, s: &Settings) {
        let size = s.font.size.clamp(8, 72) as f64;
        let family = ns(&s.font.family);
        let font = NSFontManager::sharedFontManager(self.window.mtm())
            .fontWithFamily_traits_weight_size(&family, NSFontTraitMask::empty(), 5, size)
            .or_else(|| NSFont::fontWithName_size(&family, size))
            .unwrap_or_else(|| NSFont::systemFontOfSize(size));
        self.source.setFont(Some(&font));
        self.output.setFont(Some(&font));
    }
    pub fn status(&self, c: &Controller) {
        update_status(&self.status_label, &c.status, c.is_error);
    }
    pub fn refresh(&mut self, c: &Controller, choices: bool) {
        let busy = c.is_busy();
        if self.last_text != c.translation {
            let text = &c.translation;
            if let Some(delta) = text
                .strip_prefix(&self.last_text)
                .filter(|_| !self.last_text.is_empty())
            {
                // Cocoa ranges use UTF-16 code units, not bytes or scalar count.
                let range = NSRange::new(self.output.string().length(), 0);
                self.output
                    .replaceCharactersInRange_withString(range, &ns(delta));
            } else {
                self.output.setString(&ns(text));
                self.output.setSelectedRange(NSRange::new(0, 0));
                self.output.scrollRangeToVisible(NSRange::new(0, 0));
            }
            self.last_text.clone_from(text);
            self.output_count
                .setStringValue(&ns(&format!("{} симв.", text.chars().count())));
        }
        self.copy.setEnabled(!c.translation.is_empty());
        self.copy_hide.setEnabled(!c.translation.is_empty());
        self.enable_choices(!busy && choices);
        self.clear
            .setEnabled(!busy && (!self.source.string().is_empty() || !self.last_text.is_empty()));
        if busy != self.busy {
            self.busy = busy;
            let mut r = self.status_label.frame();
            let width = self
                .window
                .contentView()
                .expect("window")
                .bounds()
                .size
                .width;
            r.origin.x = if busy { 45. } else { 20. };
            r.size.width = width - r.origin.x - 20.;
            self.status_label.setFrame(r);
            self.translate.setTitle(&ns(if busy {
                "Остановить"
            } else {
                "Перевести"
            }));
            // SAFETY: nil sender is valid for these target-action methods.
            unsafe {
                if busy {
                    self.spinner.startAnimation(None)
                } else {
                    self.spinner.stopAnimation(None)
                }
            }
        }
        self.status(c);
    }

    pub fn action(&self, action: Action, c: &mut Controller) -> Result<Effect, String> {
        use Action::*;
        match action {
            Profile => {
                let s = &mut c.config.settings;
                s.languages.current = s
                    .languages
                    .available
                    .get(pick(&self.language))
                    .cloned()
                    .unwrap_or_default();
                s.models.current = s.models.available.get(pick(&self.model)).map(|v| v.key());
                s.prompts.current = s.prompts.available.get(pick(&self.prompt)).cloned();
                self.api_button(c);
                return Ok(Effect::Persist);
            }
            Translate if c.is_busy() => c.cancel(),
            Translate => {
                c.source = self.source.string().to_string();
                if !c.demo && !c.source.trim().is_empty() {
                    if let Some(m) = c.current_model() {
                        authorize(self.window.mtm(), c, &m, false, false)?;
                    }
                }
                c.start()?;
            }
            Paste => {
                self.focus();
                // SAFETY: user explicitly requested AppKit's plain-text paste.
                unsafe { self.source.pasteAsPlainText(None) };
                self.source_changed();
            }
            Copy | CopyHide => {
                if c.translation.is_empty() {
                    return Err("Пока нет текста для копирования.".into());
                }
                let b = NSPasteboard::generalPasteboard();
                b.clearContents();
                // SAFETY: AppKit plain-text type, backed by a non-null global.
                if !b.setString_forType(&ns(&c.translation), unsafe { NSPasteboardTypeString }) {
                    return Err("Буфер обмена недоступен.".into());
                }
                c.set_status("Перевод скопирован.", false);
                if action == CopyHide {
                    return Ok(Effect::Hide);
                }
            }
            Clear if !c.is_busy() => {
                self.set_source("");
                self.focus();
                c.source.clear();
                c.translation.clear();
                c.set_status("Готов к переводу", false);
            }
            Smaller | Larger | DefaultSize => {
                let font = &mut c.config.settings.font;
                font.size = match action {
                    Larger => font.size + 1,
                    Smaller => font.size - 1,
                    _ => Settings::default().font.size,
                }
                .clamp(8, 72);
                self.apply_font(&c.config.settings);
                c.set_status(
                    format!("Размер текста: {} пт", c.config.settings.font.size),
                    false,
                );
                return Ok(Effect::Persist);
            }
            _ => {}
        }
        Ok(Effect::NoChange)
    }
}

impl MainWindow {
    pub fn test_input(&self) -> Result<R<NSButton>, String> {
        if !self.window.isVisible()
            || !self.source.isEditable()
            || self.output.isEditable()
            || self.source.string().to_string() != translator_native::EXAMPLE
            || !self.output.string().is_empty()
            || self.language.numberOfItems() == 0
            || self.model.numberOfItems() == 0
            || self.prompt.numberOfItems() == 0
            || !self.translate.isEnabled()
        {
            return Err("Native input controls are not ready".into());
        }
        Ok(self.translate.clone())
    }
    pub fn test_result(&self, expected: &str) -> Result<(), String> {
        if !expected.contains("Новая панель управления")
            || self.output.string().to_string() != expected
            || !self.copy.isEnabled()
            || !self.copy_hide.isEnabled()
        {
            return Err("Unexpected output controls after translation".into());
        }
        Ok(())
    }
}
