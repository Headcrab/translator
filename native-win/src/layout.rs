//! Positions are in 96-DPI logical pixels. The Win32 surface handles
//! scaling, native control metrics and real layout. Tests use the same code.
pub trait Surface {
    fn dims(&self) -> (i32, i32);
    fn place(&self, id: usize, x: i32, y: i32, width: i32, height: i32);
    fn visible(&self, id: usize, shown: bool);
}
pub const LANG: usize = 101;
pub const LANG_TITLE: usize = 102;
pub const MODEL: usize = 103;
pub const MODEL_TITLE: usize = 104;
pub const PROMPT: usize = 105;
pub const PROMPT_TITLE: usize = 106;
pub const SOURCE: usize = 110;
pub const RESULT: usize = 111;
pub const SOURCE_TITLE: usize = 112;
pub const RESULT_TITLE: usize = 113;
pub const GO: usize = 120;
pub const COPY: usize = 121;
pub const COPY_HIDE: usize = 122;
pub const RESET: usize = 123;
pub const PREFS: usize = 124;
pub const STATUS: usize = 125;
pub const PROGRESS: usize = 126;
pub const FILTER: usize = 710;
pub const ITEMS: usize = 711;
pub const ADD: usize = 712;
pub const REMOVE: usize = 713;
pub const UP: usize = 714;
pub const DOWN: usize = 715;
pub const PROVIDER_LABEL: usize = 720;
pub const PROVIDER: usize = 721;
pub const STREAM: usize = 722;
pub const MODEL_LABEL: usize = 723;
pub const MODEL_ID: usize = 724;
pub const URL_LABEL: usize = 725;
pub const URL: usize = 726;
pub const ENV_LABEL: usize = 727;
pub const ENV: usize = 728;
pub const KEY_LABEL: usize = 729;
pub const TOKEN: usize = 730;
pub const FOLDER_LABEL: usize = 731;
pub const FOLDER: usize = 732;
pub const REFRESH: usize = 733;
pub const SEARCH: usize = 734;
pub const CATALOG: usize = 735;
pub const NAME_LABEL: usize = 740;
pub const ENTRY_NAME: usize = 741;
pub const PROMPT_BODY_LABEL: usize = 742;
pub const BODY: usize = 743;
pub const TITLE_UI: usize = 750;
pub const THEME_LABEL: usize = 751;
pub const THEME: usize = 752;
pub const FONT_LABEL: usize = 753;
pub const FONT: usize = 754;
pub const CHOOSE_FONT: usize = 755;
pub const TITLE_CAPTURE: usize = 756;
pub const CTRL: usize = 757;
pub const ALT: usize = 758;
pub const SHIFT: usize = 759;
pub const WIN: usize = 760;
pub const KEY: usize = 761;
pub const HINT_CAPTURE: usize = 762;
pub const SMALL: usize = 763;
pub const TRAY: usize = 764;
pub const TITLE_FILE: usize = 770;
pub const PATH: usize = 771;
pub const HINT_FILE: usize = 772;
pub const IMPORT: usize = 773;
pub const EXPORT: usize = 774;
pub const NOTICE: usize = 780;
pub const SAVE: usize = 781;
pub const REVERT: usize = 782;
pub const NAV: usize = 700;
pub const REVERT_ENTRY: usize = 783;
pub fn layout_main(w: &impl Surface) {
    let (width, height) = w.dims();
    let pad = if width < 700 { 10 } else { 18 };
    let area = width - 2 * pad;
    let room = area - 125;
    let l = (room / 4).clamp(112, 205);
    let p = (room * 30 / 100).clamp(113, 320);
    let model = room - l - p - 12;
    for (id, label, x, n) in [
        (LANG, LANG_TITLE, pad, l),
        (MODEL, MODEL_TITLE, pad + l + 9, model),
        (PROMPT, PROMPT_TITLE, pad + l + model + 18, p),
    ] {
        w.place(label, x, 13, n, 20);
        w.place(id, x, 35, n, 300);
    }
    w.place(PREFS, width - pad - 110, 32, 110, 28);
    let bottom = height - 102;
    if width >= 746 {
        let half = (area - 14) / 2;
        for (id, title, x, size) in [
            (SOURCE, SOURCE_TITLE, pad, half),
            (RESULT, RESULT_TITLE, pad + half + 14, area - half - 14),
        ] {
            w.place(title, x, 80, size, 21);
            w.place(id, x, 104, size, bottom - 104);
        }
    } else {
        let half = (bottom - 72) / 2;
        for (id, title, y) in [
            (SOURCE, SOURCE_TITLE, 72),
            (RESULT, RESULT_TITLE, 72 + half + 3),
        ] {
            w.place(title, pad, y, area, 19);
            w.place(id, pad, y + 21, area, half - 24);
        }
    }
    let y = height - 86;
    let compact = area < 655;
    let first = if compact { 117 } else { 166 };
    let last = if compact { 144 } else { 190 };
    let middle = if compact { 97 } else { 126 };
    w.place(GO, pad, y, first, 34);
    w.place(
        RESET,
        pad + first + 8,
        y,
        if compact { 85 } else { 108 },
        34,
    );
    w.place(COPY, width - pad - last - middle - 8, y, middle, 34);
    w.place(COPY_HIDE, width - pad - last, y, last, 34);
    w.place(PROGRESS, pad, bottom + 4, area, 4);
    w.place(STATUS, pad, height - 41, area, 38);
}

pub fn layout_settings(w: &impl Surface, page: usize, yandex: bool) {
    let (width, h) = w.dims();
    let pad = 16;
    let bottom = h - 62;
    let top = 52;
    let area = width - pad * 2;
    w.place(NAV, 10, 10, width - 20, 31);
    w.place(NOTICE, pad, h - 46, area - 250, 40);
    w.place(SAVE, width - pad - 230, h - 47, 114, 32);
    w.place(REVERT, width - pad - 106, h - 47, 106, 32);
    if page < 3 {
        let left = (area * 34 / 100).clamp(192, 385);
        let a = (left - 8) / 2;
        let x = pad + left + 18;
        let right = width - pad - x;
        w.place(FILTER, pad, top, left, 26);
        w.place(ITEMS, pad, top + 34, left, bottom - top - 146);
        w.place(ADD, pad, bottom - 67, a, 29);
        w.place(REVERT_ENTRY, pad, bottom - 104, left, 29);
        w.place(REMOVE, pad + a + 8, bottom - 67, a, 29);
        w.place(UP, pad, bottom - 30, a, 29);
        w.place(DOWN, pad + a + 8, bottom - 30, a, 29);
        if page == 0 {
            w.visible(FOLDER, yandex);
            w.visible(FOLDER_LABEL, yandex);
            let label = 92;
            let field = x + label;
            let rest = right - label;
            let step = if h < 536 { 33 } else { 39 };
            for (i, (lab, id)) in [
                (PROVIDER_LABEL, PROVIDER),
                (MODEL_LABEL, MODEL_ID),
                (URL_LABEL, URL),
                (ENV_LABEL, ENV),
                (KEY_LABEL, TOKEN),
                (FOLDER_LABEL, FOLDER),
            ]
            .into_iter()
            .enumerate()
            {
                if id == FOLDER && !yandex {
                    continue;
                }
                let y = top + i as i32 * step;
                w.place(lab, x, y + 5, label - 4, 23);
                if id == PROVIDER {
                    let stream = if rest < 300 { 123 } else { 142 };
                    w.place(id, field, y, rest - stream - 6, 290);
                    w.place(STREAM, field + rest - stream, y, stream, 24);
                } else {
                    w.place(id, field, y, rest, 26);
                }
            }
            let y = top + if yandex { 6 } else { 5 } * step;
            w.place(REFRESH, x, y, 148, 28);
            w.place(SEARCH, x + 156, y + 1, right - 156, 26);
            w.place(CATALOG, x, y + 37, right, bottom - y - 37);
        } else {
            w.place(NAME_LABEL, x, top, right, 21);
            w.place(ENTRY_NAME, x, top + 23, right, 27);
            if page == 1 {
                w.place(PROMPT_BODY_LABEL, x, top + 68, right, 31);
                w.place(BODY, x, top + 103, right, bottom - top - 103);
            }
        }
    } else if page == 3 {
        let x = pad + 10;
        w.place(TITLE_UI, x, top, area - 20, 21);
        w.place(THEME_LABEL, x, top + 34, 136, 25);
        w.place(THEME, x + 142, top + 30, 240, 200);
        w.place(FONT_LABEL, x, top + 75, 136, 24);
        w.place(FONT, x + 142, top + 75, 226, 24);
        w.place(CHOOSE_FONT, x + 382, top + 69, 166, 28);
        w.place(TITLE_CAPTURE, x, top + 120, area - 20, 24);
        for (i, id) in [CTRL, ALT, SHIFT, WIN].into_iter().enumerate() {
            w.place(id, x + i as i32 * 80, top + 151, 78, 25);
        }
        w.place(KEY, x + 321, top + 151, 190, 270);
        w.place(HINT_CAPTURE, x, top + 188, area - 20, 44);
        w.place(SMALL, x, top + 245, area - 20, 27);
        w.place(TRAY, x, top + 279, area - 20, 27);
    } else {
        w.place(TITLE_FILE, pad, top, area, 24);
        w.place(PATH, pad, top + 32, area, 65);
        w.place(HINT_FILE, pad, top + 119, area, 85);
        w.place(IMPORT, pad, top + 221, 162, 32);
        w.place(EXPORT, pad + 172, top + 221, 162, 32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[derive(Debug, Clone, Copy)]
    struct Boxed {
        id: usize,
        x: i32,
        y: i32,
        r: i32,
        b: i32,
    }
    struct Probe(i32, i32, i32, RefCell<Vec<Boxed>>);
    impl Surface for Probe {
        fn dims(&self) -> (i32, i32) {
            (self.0, self.1)
        }
        fn visible(&self, _: usize, _: bool) {}
        fn place(&self, id: usize, x: i32, y: i32, w: i32, height: i32) {
            // Native combo height includes its transient popup; only the
            // closed 24px control occupies the permanent client area.
            let h = if matches!(id, LANG | MODEL | PROMPT | PROVIDER | THEME | KEY) {
                24
            } else {
                height
            };
            let px = |v: i32| (v * self.2 + 48) / 96;
            let a = Boxed {
                id,
                x: px(x),
                y: px(y),
                r: px(x) + px(w),
                b: px(y) + px(h),
            };
            assert!(
                x >= 0
                    && y >= 0
                    && w > 0
                    && h > 0
                    && a.r <= px(self.0) + 1
                    && a.b <= px(self.1) + 1,
                "outside {}×{} {a:?}",
                self.0,
                self.1
            );
            for other in self.3.borrow().iter() {
                assert!(
                    a.id != other.id
                        && (a.r <= other.x || other.r <= a.x || a.b <= other.y || other.b <= a.y),
                    "overlap at {}×{} dpi={}: {a:?} {other:?}",
                    self.0,
                    self.1,
                    self.2
                );
            }
            self.3.borrow_mut().push(a);
        }
    }

    #[test]
    fn compact_and_full_main_layout_keeps_both_editors_and_actions_visible() {
        for w in [
            548, 550, 560, 674, 675, 676, 679, 680, 699, 700, 701, 745, 746, 747, 800, 1080, 1280,
            1920, 3200,
        ] {
            for h in [350, 365, 400, 580, 700, 1080, 1600] {
                for dpi in [96, 120, 144, 168, 192] {
                    let p = Probe(w, h, dpi, RefCell::default());
                    layout_main(&p);
                    let boxes = p.3.borrow();
                    for id in [
                        LANG, MODEL, PROMPT, GO, COPY, COPY_HIDE, PREFS, SOURCE, RESULT,
                    ] {
                        assert!(boxes.iter().any(|b| b.id == id), "missing {id}");
                    }
                    let a = boxes.iter().find(|b| b.id == SOURCE).unwrap();
                    let b = boxes.iter().find(|b| b.id == RESULT).unwrap();
                    assert_eq!(w >= 746, a.y == b.y);
                }
            }
        }
    }
    #[test]
    fn settings_pages_do_not_overlap_across_dpi_or_yandex_layout() {
        for w in [650, 654, 670, 800, 900, 1080, 1280, 1920] {
            for h in [435, 450, 480, 535, 536, 537, 660, 1080] {
                for dpi in [96, 120, 144, 168, 192] {
                    for (page, yandex) in [
                        (0, true),
                        (0, false),
                        (1, false),
                        (2, false),
                        (3, false),
                        (4, false),
                    ] {
                        let p = Probe(w, h, dpi, RefCell::default());
                        layout_settings(&p, page, yandex);
                        let boxes = p.3.borrow();
                        assert_eq!(yandex, boxes.iter().any(|b| b.id == FOLDER));
                        assert_eq!(page == 1, boxes.iter().any(|b| b.id == BODY));
                        assert_eq!(page < 3, boxes.iter().any(|b| b.id == REVERT_ENTRY));
                        for id in [NAV, SAVE, REVERT, NOTICE] {
                            assert!(boxes.iter().any(|b| b.id == id));
                        }
                    }
                }
            }
        }
    }
}
