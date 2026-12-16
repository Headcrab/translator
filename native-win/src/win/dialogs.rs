use super::*;

pub(super) fn message(owner: HWND, s: &str, flags: u32) -> i32 {
    unsafe { MessageBoxW(owner, wide(s).as_ptr(), w!("Translator Rust"), flags) }
}
pub(super) fn error(owner: HWND, s: &str) {
    message(owner, s, MB_OK | MB_ICONERROR);
}
pub(super) fn confirm(owner: HWND, s: &str) -> bool {
    message(owner, s, MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION) == IDYES
}

// Only this fixed URL is allowed. The link notification never supplies a command,
// a user-controlled URL or an argument to a shell interpreter.
fn open_repository(h: HWND) {
    let result = unsafe {
        ShellExecuteW(
            h,
            w!("open"),
            wide(REPOSITORY).as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
    if (result as isize) <= 32 {
        error(h, &format!("Не удалось запустить браузер.\n\n{REPOSITORY}"))
    }
}
unsafe extern "system" fn on_link(h: HWND, msg: u32, _: usize, _: isize, _: isize) -> i32 {
    if msg == TDN_HYPERLINK_CLICKED as u32 {
        open_repository(h);
    }
    0
}
pub(super) fn about(owner: HWND) {
    let title = wide(&format!("О программе • {NAME}"));
    let name = wide(NAME);
    let body=wide(&format!(
        "Версия {VERSION} для Windows (x64)\n\nПеревод текста с помощью языковых моделей.\n\n<a href=\"{REPOSITORY}\">{REPOSITORY}</a>"
    ));
    let dialog = TASKDIALOGCONFIG {
        cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
        hwndParent: owner,
        hInstance: unsafe { GetModuleHandleW(null()) },
        dwFlags: TDF_ENABLE_HYPERLINKS
            | TDF_POSITION_RELATIVE_TO_WINDOW
            | TDF_ALLOW_DIALOG_CANCELLATION
            | TDF_SIZE_TO_CONTENT,
        dwCommonButtons: TDCBF_CLOSE_BUTTON,
        pszWindowTitle: title.as_ptr(),
        pszMainInstruction: name.as_ptr(),
        pszContent: body.as_ptr(),
        Anonymous1: TASKDIALOGCONFIG_0 {
            pszMainIcon: 1usize as _,
        },
        pfCallback: Some(on_link),
        ..Default::default()
    };
    if unsafe { TaskDialogIndirect(&dialog, null_mut(), null_mut(), null_mut()) } < 0
        && confirm(
            owner,
            &format!("{NAME}\nВерсия {VERSION}\n{REPOSITORY}\n\nОткрыть страницу проекта?"),
        )
    {
        open_repository(owner);
    }
}
pub(super) fn consent(
    owner: HWND,
    c: &mut Controller,
    m: &llm::Model,
    models: bool,
    require: bool,
) -> bool {
    if c.demo || (!require && !c.needs_consent(m)) {
        return true;
    }
    let target = Controller::connection_label(m);
    let action = if models {
        "запрос списка моделей"
    } else {
        "исходный текст и промпт"
    };
    let auth = if m.access_token.trim().is_empty() {
        ""
    } else {
        " и API-ключ"
    };
    if !confirm(owner,&format!(
        "Нестандартное подключение\n\n{target}\n\nРазрешить отправить {action}{auth} этому серверу?\n\nРазрешение действует только в текущем сеансе до изменения настроек."
    )){return false}
    c.approve(m);
    true
}
pub(super) fn file(owner: HWND, save: bool) -> Result<Option<PathBuf>, String> {
    let mut buf = vec![0u16; 32768];
    if save {
        let default = wide("Translator-settings.json");
        buf[..default.len()].copy_from_slice(&default);
    }
    let mut dlg = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: w!("Настройки Translator (*.json)\0*.json\0Все файлы (*.*)\0*.*\0"),
        nFilterIndex: 1,
        lpstrDefExt: w!("json"),
        lpstrTitle: if save {
            w!("Экспорт настроек без API-ключей")
        } else {
            w!("Импорт настроек")
        },
        lpstrFile: buf.as_mut_ptr(),
        nMaxFile: buf.len() as u32,
        Flags: OFN_EXPLORER
            | OFN_NOCHANGEDIR
            | OFN_PATHMUSTEXIST
            | OFN_HIDEREADONLY
            | if save {
                OFN_OVERWRITEPROMPT
            } else {
                OFN_FILEMUSTEXIST
            },
        ..Default::default()
    };
    let result = unsafe {
        if save {
            GetSaveFileNameW(&mut dlg)
        } else {
            GetOpenFileNameW(&mut dlg)
        }
    };
    if result == 0 {
        let code = unsafe { CommDlgExtendedError() };
        return if code == 0 {
            Ok(None)
        } else {
            Err(format!("Не удалось открыть диалог файлов (0x{code:X})."))
        };
    }
    let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    Ok(Some(PathBuf::from(OsString::from_wide(&buf[..end]))))
}
pub(super) fn font_dialog(owner: HWND, font: &config::Font) -> Option<config::Font> {
    let mut lf = editor_font(font, dpi(owner));
    let mut dialog = CHOOSEFONTW {
        lStructSize: size_of::<CHOOSEFONTW>() as u32,
        hwndOwner: owner,
        lpLogFont: &mut lf,
        Flags: CF_SCREENFONTS
            | CF_INITTOLOGFONTSTRUCT
            | CF_LIMITSIZE
            | CF_NOVERTFONTS
            | CF_FORCEFONTEXIST
            | CF_NOSTYLESEL,
        iPointSize: font.size * 10,
        nSizeMin: 8,
        nSizeMax: 72,
        ..Default::default()
    };
    if unsafe { ChooseFontW(&mut dialog) } == 0 {
        return None;
    }
    let end = lf
        .lfFaceName
        .iter()
        .position(|v| *v == 0)
        .unwrap_or(lf.lfFaceName.len());
    Some(config::Font {
        family: String::from_utf16_lossy(&lf.lfFaceName[..end]),
        size: ((dialog.iPointSize + 5) / 10).clamp(8, 72),
    })
}
