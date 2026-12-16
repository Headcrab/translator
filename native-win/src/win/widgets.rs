//! Win32 ownership and conversions. Control handles live exactly as long as their
//! parent window. No Rust borrow or pointer to an App is stored in a window.
use super::*;

pub(super) const COMMAND: u32 = WM_APP + 31;
pub(super) const LAYOUT: u32 = WM_APP + 32;
pub(super) const WAKE: u32 = WM_APP + 33;
pub(super) const RETHEME: u32 = WM_APP + 34;
pub(super) const CLOSE: usize = 4010;
const DARK: isize = 1;
const EDITOR: isize = 2;
const SILENT: isize = 4;
const DARK_SURFACE: u32 = 0x222222;
const DARK_INPUT: u32 = 0x313131;

pub(super) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub(super) fn send(hwnd: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    // Only called for live HWNDs owned by this UI thread. Any buffered data is
    // retained by the caller for the duration of this synchronous call.
    unsafe { SendMessageW(hwnd, msg, wp, lp) }
}
pub(super) fn text(h: HWND) -> String {
    unsafe {
        let mut v = vec![0u16; GetWindowTextLengthW(h) as usize + 1];
        let n = GetWindowTextW(h, v.as_mut_ptr(), v.len() as i32);
        as_plain(&String::from_utf16_lossy(&v[..n.max(0) as usize]))
    }
}
pub(super) fn set(h: HWND, s: &str) {
    // Suppress notifications only for this synchronous programmatic update.
    unsafe {
        let parent = GetParent(h);
        let old = GetWindowLongPtrW(parent, GWLP_USERDATA);
        SetWindowLongPtrW(parent, GWLP_USERDATA, old | SILENT);
        SetWindowTextW(h, wide(&as_windows(s)).as_ptr());
        SetWindowLongPtrW(parent, GWLP_USERDATA, old);
    }
}
pub(super) fn focus(h: HWND) {
    unsafe {
        SetFocus(h);
    }
}
pub(super) fn enable(h: HWND, on: bool) {
    unsafe {
        EnableWindow(h, on as i32);
    }
}
pub(super) fn show(h: HWND, on: bool) {
    unsafe {
        ShowWindow(h, if on { SW_SHOWNA } else { SW_HIDE });
    }
}
pub(super) fn checked(h: HWND) -> bool {
    send(h, BM_GETCHECK, 0, 0) == BST_CHECKED as isize
}
pub(super) fn check(h: HWND, on: bool) {
    send(h, BM_SETCHECK, on as usize, 0);
}
pub(super) fn cue(h: HWND, s: &str) {
    send(h, EM_SETCUEBANNER, 1, wide(s).as_ptr() as isize);
}
pub(super) fn held(key: u16) -> bool {
    unsafe { GetKeyState(i32::from(key)) < 0 }
}
pub(super) fn is_edit(h: HWND) -> bool {
    let mut name = [0; 20];
    let n = unsafe { GetClassNameW(h, name.as_mut_ptr(), 20) };
    n == 4 && String::from_utf16_lossy(&name[..4]).eq_ignore_ascii_case("edit")
}
pub(super) fn raise(h: HWND) {
    unsafe {
        ShowWindow(
            h,
            if IsIconic(h) != 0 {
                SW_RESTORE
            } else {
                SW_SHOW
            },
        );
        SetForegroundWindow(h);
    }
}
pub(super) fn combo(h: HWND, items: &[(usize, String)], selected: Option<usize>) {
    populate(h, items, selected, true)
}
pub(super) fn options(h: HWND, names: &[&str], selected: Option<usize>) {
    combo(
        h,
        &names
            .iter()
            .enumerate()
            .map(|(i, v)| (i, v.to_string()))
            .collect::<Vec<_>>(),
        selected,
    )
}
pub(super) fn listbox(h: HWND, items: &[(usize, String)], selected: Option<usize>) {
    populate(h, items, selected, false)
}
fn populate(h: HWND, items: &[(usize, String)], selected: Option<usize>, combo: bool) {
    let (clear, add, data, choose) = if combo {
        (CB_RESETCONTENT, CB_ADDSTRING, CB_SETITEMDATA, CB_SETCURSEL)
    } else {
        (LB_RESETCONTENT, LB_ADDSTRING, LB_SETITEMDATA, LB_SETCURSEL)
    };
    let mut current = -1;
    // WM_SETREDRAW(TRUE) makes hidden controls visible. Never toggle it on
    // hidden pages or on a window which has not been shown yet.
    let visible = unsafe { IsWindowVisible(h) } != 0;
    if visible {
        send(h, WM_SETREDRAW, 0, 0);
    }
    send(h, clear, 0, 0);
    for (i, title) in items {
        let idx = send(h, add, 0, wide(title).as_ptr() as isize);
        if idx >= 0 {
            send(h, data, idx as usize, *i as isize);
            if Some(*i) == selected {
                current = idx;
            }
        }
    }
    send(h, choose, current as usize, 0);
    if visible {
        send(h, WM_SETREDRAW, 1, 0);
        unsafe {
            InvalidateRect(h, null(), 1);
        }
    }
}
pub(super) fn selected(h: HWND, combo: bool) -> Option<usize> {
    let row = send(h, if combo { CB_GETCURSEL } else { LB_GETCURSEL }, 0, 0);
    if row < 0 {
        return None;
    }
    usize::try_from(send(
        h,
        if combo {
            CB_GETITEMDATA
        } else {
            LB_GETITEMDATA
        },
        row as usize,
        0,
    ))
    .ok()
}
pub(super) fn dpi(h: HWND) -> i32 {
    (unsafe { GetDpiForWindow(h) } as i32).max(96)
}
fn px(v: i32, dpi: i32) -> i32 {
    (v * dpi + 48) / 96
}
fn dp(v: i32, dpi: i32) -> i32 {
    (v * 96 + dpi / 2) / dpi
}
fn make_color(hdc: HDC, color: u32) -> HBRUSH {
    unsafe {
        SetDCBrushColor(hdc, color);
        SetBkColor(hdc, color);
        SetTextColor(hdc, 0xf1f1f1);
        GetStockObject(DC_BRUSH)
    }
}
unsafe extern "system" fn window_proc(h: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    // No callbacks into the Rust state machine: Windows may re-enter this
    // function during a modal dialog, a focus change, or a text update.
    let flags = GetWindowLongPtrW(h, GWLP_USERDATA);
    match msg {
        WM_CLOSE => {
            PostMessageW(h, COMMAND, CLOSE, 0);
            return 0;
        }
        WM_COMMAND => {
            let n = (wp >> 16) as u32;
            if flags & SILENT == 0
                && matches!(
                    n,
                    BN_CLICKED | CBN_SELCHANGE | LBN_DBLCLK | EN_CHANGE | CBN_EDITCHANGE
                )
            {
                // A custom window has no dialog template and no implicit
                // IDOK button. Preserve native Enter / Esc keyboard routes.
                let id = match wp & 0xffff {
                    1 if flags & EDITOR != 0 => SAVE,
                    1 => MENU_GO,
                    2 if flags & EDITOR != 0 => CLOSE,
                    2 => HIDE,
                    id => id,
                };
                PostMessageW(h, COMMAND, id, n as isize);
            }
            return 0;
        }
        WM_NOTIFY if wp == NAV => {
            PostMessageW(h, COMMAND, NAV, 0);
            return 0;
        }
        WM_GETMINMAXINFO if lp != 0 => {
            let mm = &mut *(lp as *mut MINMAXINFO);
            let d = dpi(h);
            let (w, y) = if flags & EDITOR != 0 {
                (670, 493)
            } else {
                (566, 428)
            };
            mm.ptMinTrackSize = POINT {
                x: px(w, d),
                y: px(y, d),
            };
            return 0;
        }
        WM_DPICHANGED if lp != 0 => {
            let rect = &*(lp as *const RECT);
            SetWindowPos(
                h,
                null_mut(),
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            PostMessageW(h, RETHEME, 0, 0);
            return 0;
        }
        WM_SIZE if wp != SIZE_MINIMIZED as usize => {
            PostMessageW(h, LAYOUT, 0, 0);
            return 0;
        }
        WM_SETTINGCHANGE | WM_SYSCOLORCHANGE => {
            PostMessageW(h, RETHEME, 0, 0);
        }
        WM_ERASEBKGND if flags & DARK != 0 => {
            let mut rect = RECT::default();
            GetClientRect(h, &mut rect);
            FillRect(wp as HDC, &rect, make_color(wp as HDC, DARK_SURFACE));
            return 1;
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX | WM_CTLCOLORBTN
            if flags & DARK != 0 =>
        {
            let input = msg == WM_CTLCOLOREDIT || msg == WM_CTLCOLORLISTBOX || is_edit(lp as HWND);
            return make_color(wp as HDC, if input { DARK_INPUT } else { DARK_SURFACE }) as isize;
        }
        WM_CTLCOLORSTATIC if is_edit(lp as HWND) => {
            SetBkColor(wp as HDC, GetSysColor(COLOR_WINDOW));
            SetTextColor(wp as HDC, GetSysColor(COLOR_WINDOWTEXT));
            return GetSysColorBrush(COLOR_WINDOW) as isize;
        }
        _ => {}
    }
    DefWindowProcW(h, msg, wp, lp)
}

pub(super) fn register() -> Result<(), String> {
    unsafe {
        let init = INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_STANDARD_CLASSES | ICC_TAB_CLASSES | ICC_PROGRESS_CLASS | ICC_LINK_CLASS,
        };
        if InitCommonControlsEx(&init) == 0 {
            return Err("Windows не загрузила стандартные элементы интерфейса.".into());
        }
        let module = GetModuleHandleW(null());
        let icon =
            |size: i32| LoadImageW(module, 1usize as _, IMAGE_ICON, size, size, LR_SHARED) as HICON;
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(window_proc),
            hInstance: module,
            hIcon: icon(32),
            hIconSm: icon(16),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: GetSysColorBrush(COLOR_BTNFACE),
            lpszClassName: w!("Headcrab.Translator.Win32"),
            ..Default::default()
        };
        if RegisterClassExW(&class) == 0 {
            return Err("Не удалось зарегистрировать окно Translator.".into());
        }
    }
    Ok(())
}

pub(super) fn editor_font(f: &config::Font, d: i32) -> LOGFONTW {
    let mut font = LOGFONTW {
        lfHeight: -(f.size.clamp(8, 72) * d + 36) / 72,
        lfWeight: FW_NORMAL as i32,
        lfCharSet: DEFAULT_CHARSET,
        lfQuality: CLEARTYPE_QUALITY,
        ..Default::default()
    };
    for (to, from) in font.lfFaceName[..31]
        .iter_mut()
        .zip(f.family.encode_utf16())
    {
        *to = from;
    }
    font
}
fn dark_theme(mode: &str) -> bool {
    unsafe {
        use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
        let mut hc = HIGHCONTRASTW {
            cbSize: size_of::<HIGHCONTRASTW>() as u32,
            ..Default::default()
        };
        if SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            hc.cbSize,
            (&mut hc as *mut HIGHCONTRASTW).cast(),
            0,
        ) != 0
            && hc.dwFlags & HCF_HIGHCONTRASTON != 0
        {
            return false;
        }
        if mode != "system" {
            return mode == "dark";
        }
        let mut light = 1u32;
        let mut bytes = 4;
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&mut light as *mut u32).cast(),
            &mut bytes,
        ) == 0
            && light == 0
    }
}

pub(super) struct Window {
    pub h: HWND,
    ids: Vec<usize>,
    fonts: Vec<HFONT>,
    pub d: i32,
    missing: bool,
}
impl Window {
    pub fn new(
        owner: HWND,
        title: &str,
        g: &config::Geometry,
        menu: HMENU,
    ) -> Result<Self, String> {
        let secondary = !owner.is_null();
        unsafe {
            let style = if secondary {
                WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_THICKFRAME
            } else {
                WS_OVERLAPPEDWINDOW
            };
            let h = CreateWindowExW(
                WS_EX_CONTROLPARENT,
                w!("Headcrab.Translator.Win32"),
                wide(title).as_ptr(),
                style | WS_CLIPCHILDREN,
                g.x,
                g.y,
                720,
                560,
                owner,
                menu,
                GetModuleHandleW(null()),
                null(),
            );
            if h.is_null() {
                return Err("Не удалось создать окно Translator.".into());
            }
            if secondary {
                SetWindowLongPtrW(h, GWLP_USERDATA, EDITOR);
            }
            let monitor = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(monitor, &mut info) != 0 {
                let area = info.rcWork;
                let d = dpi(h);
                let (mw, mh) = if secondary { (670, 493) } else { (566, 428) };
                let w = px(g.width.max(mw), d).min(area.right - area.left);
                let height = px(g.height.max(mh), d).min(area.bottom - area.top);
                let x = g.x.clamp(area.left, area.right - w);
                let y = g.y.clamp(area.top, area.bottom - height);
                SetWindowPos(
                    h,
                    null_mut(),
                    x,
                    y,
                    w,
                    height,
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }
            Ok(Self {
                h,
                ids: vec![],
                fonts: vec![],
                d: dpi(h),
                missing: false,
            })
        }
    }
    pub fn geometry(&self) -> Option<config::Geometry> {
        unsafe {
            if IsIconic(self.h) != 0 || IsZoomed(self.h) != 0 || IsWindowVisible(self.h) == 0 {
                return None;
            }
            let mut r = RECT::default();
            if GetWindowRect(self.h, &mut r) == 0 {
                return None;
            }
            let d = dpi(self.h);
            Some(config::Geometry {
                x: r.left,
                y: r.top,
                width: dp(r.right - r.left, d),
                height: dp(r.bottom - r.top, d),
            })
        }
    }
    pub fn dims(&self) -> (i32, i32) {
        let mut r = RECT::default();
        unsafe {
            GetClientRect(self.h, &mut r);
        }
        (dp(r.right, self.d), dp(r.bottom, self.d))
    }
    pub fn at(&self, id: usize) -> HWND {
        unsafe { GetDlgItem(self.h, id as i32) }
    }
    pub fn txt(&self, id: usize) -> String {
        text(self.at(id))
    }
    pub fn put(&self, id: usize, s: &str) {
        set(self.at(id), s)
    }
    pub fn select(&self, id: usize) -> Option<usize> {
        selected(self.at(id), true)
    }
    pub fn on(&self, id: usize) -> bool {
        checked(self.at(id))
    }
    pub fn flag(&self, id: usize, on: bool) {
        check(self.at(id), on)
    }
    pub fn enabled(&self, id: usize, on: bool) {
        enable(self.at(id), on)
    }
    pub fn visible(&self, id: usize, on: bool) {
        show(self.at(id), on)
    }
    pub fn place(&self, id: usize, x: i32, y: i32, w: i32, height: i32) {
        unsafe {
            SetWindowPos(
                self.at(id),
                null_mut(),
                px(x, self.d),
                px(y, self.d),
                px(w.max(1), self.d),
                px(height.max(1), self.d),
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
        }
    }
    pub fn add(&mut self, id: usize, class: &str, s: &str, styles: u32, ex: u32) {
        unsafe {
            let h = CreateWindowExW(
                ex,
                wide(class).as_ptr(),
                wide(s).as_ptr(),
                styles | WS_CHILD | WS_VISIBLE,
                0,
                0,
                10,
                10,
                self.h,
                id as HMENU,
                GetModuleHandleW(null()),
                null(),
            );
            if h.is_null() {
                self.missing = true;
            }
            self.ids.push(id);
        }
    }
    pub fn complete(&self) -> Result<(), String> {
        if self.missing {
            Err("Windows не создала один из элементов окна.".into())
        } else {
            Ok(())
        }
    }
    pub fn label(&mut self, id: usize, t: &str) {
        // SS_NOPREFIX: translated text and accelerator hints may contain ampersands.
        self.add(id, "STATIC", t, 0x80, 0)
    }
    pub fn button(&mut self, id: usize, t: &str) {
        self.add(id, "BUTTON", t, WS_TABSTOP | BS_PUSHBUTTON as u32, 0)
    }
    pub fn checkbox(&mut self, id: usize, t: &str) {
        self.add(id, "BUTTON", t, WS_TABSTOP | BS_AUTOCHECKBOX as u32, 0)
    }
    pub fn dropdown(&mut self, id: usize) {
        self.add(
            id,
            "COMBOBOX",
            "",
            WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
            0,
        );
        send(self.at(id), CB_SETMINVISIBLE, 12, 0);
    }
    pub fn list(&mut self, id: usize) {
        self.add(
            id,
            "LISTBOX",
            "",
            WS_TABSTOP | WS_VSCROLL | LBS_NOTIFY as u32 | LBS_NOINTEGRALHEIGHT as u32,
            WS_EX_CLIENTEDGE,
        );
    }
    pub fn edit(&mut self, id: usize, extra: u32) {
        let styles = if extra & ES_MULTILINE as u32 != 0 {
            ES_AUTOVSCROLL as u32 | WS_VSCROLL
        } else {
            ES_AUTOHSCROLL as u32
        };
        self.add(
            id,
            "EDIT",
            "",
            WS_TABSTOP | styles | extra,
            WS_EX_CLIENTEDGE,
        );
        send(self.at(id), EM_SETLIMITTEXT, 16 * 1024 * 1024, 0);
        if extra & ES_PASSWORD as u32 != 0 {
            send(self.at(id), EM_SETPASSWORDCHAR, 0x25cf, 0);
        }
    }
    pub fn theme(&mut self, settings: &Settings, bold: &[usize], editors: &[usize]) {
        self.d = dpi(self.h);
        let d = self.d;
        let dark = dark_theme(&settings.theme.mode);
        unsafe {
            let dark_value = dark as i32;
            DwmSetWindowAttribute(
                self.h,
                DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                (&dark_value as *const i32).cast(),
                4,
            );
            let previous = GetWindowLongPtrW(self.h, GWLP_USERDATA);
            SetWindowLongPtrW(
                self.h,
                GWLP_USERDATA,
                (previous & !DARK) | if dark { DARK } else { 0 },
            );
            let mut m = NONCLIENTMETRICSW {
                cbSize: size_of::<NONCLIENTMETRICSW>() as u32,
                ..Default::default()
            };
            if SystemParametersInfoForDpi(
                SPI_GETNONCLIENTMETRICS,
                m.cbSize,
                (&mut m as *mut NONCLIENTMETRICSW).cast(),
                0,
                d as u32,
            ) == 0
            {
                m.lfMessageFont = editor_font(
                    &config::Font {
                        family: "Segoe UI".into(),
                        size: 10,
                    },
                    d,
                );
            }
            let mut b = m.lfMessageFont;
            b.lfWeight = FW_SEMIBOLD as i32;
            let faces = vec![
                CreateFontIndirectW(&m.lfMessageFont),
                CreateFontIndirectW(&b),
                CreateFontIndirectW(&editor_font(&settings.font, d)),
            ];
            for &id in &self.ids {
                let h = self.at(id);
                let i = if editors.contains(&id) {
                    2
                } else if bold.contains(&id) {
                    1
                } else {
                    0
                };
                let f = if faces[i].is_null() {
                    GetStockObject(DEFAULT_GUI_FONT)
                } else {
                    faces[i]
                };
                send(h, WM_SETFONT, f as usize, 1);
                SetWindowTheme(
                    h,
                    if dark {
                        w!("DarkMode_Explorer")
                    } else {
                        null()
                    },
                    null(),
                );
                if is_edit(h) {
                    let n = px(if i == 2 { 10 } else { 5 }, d);
                    send(
                        h,
                        EM_SETMARGINS,
                        (EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize,
                        (n | (n << 16)) as isize,
                    );
                }
            }
            for old in self.fonts.drain(..) {
                if !old.is_null() {
                    DeleteObject(old);
                }
            }
            self.fonts = faces;
            RedrawWindow(
                self.h,
                null(),
                null_mut(),
                RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
            );
        }
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            if IsWindow(self.h) != 0 {
                DestroyWindow(self.h);
            }
            for f in self.fonts.drain(..) {
                if !f.is_null() {
                    DeleteObject(f);
                }
            }
        }
    }
}

impl Surface for Window {
    fn place(&self, id: usize, x: i32, y: i32, w: i32, h: i32) {
        Window::place(self, id, x, y, w, h)
    }
    fn visible(&self, id: usize, v: bool) {
        Window::visible(self, id, v)
    }
    fn dims(&self) -> (i32, i32) {
        Window::dims(self)
    }
}
