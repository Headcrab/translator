//! Small constructors for stock GTK widgets. The desktop theme owns the palette,
//! focus rings, spacing inside controls, icons and HiDPI rendering.
use gtk::{gdk, pango, prelude::*, Align, Orientation, ResponseType};
use translator_native::config::Geometry;

pub fn label(text: &str) -> gtk::Label {
    let w = gtk::Label::new(Some(text));
    w.set_xalign(0.0);
    w
}

pub fn title(text: &str) -> gtk::Label {
    let w = label("");
    w.set_markup(&format!("<b>{}</b>", gtk::glib::markup_escape_text(text)));
    w
}

pub fn note(text: &str) -> gtk::Label {
    let w = label(text);
    w.set_line_wrap(true);
    w.set_line_wrap_mode(pango::WrapMode::WordChar);
    w.set_max_width_chars(72);
    w.style_context().add_class("dim-label");
    w
}

pub fn column(spacing: i32) -> gtk::Box {
    gtk::Box::new(Orientation::Vertical, spacing)
}

pub fn row(spacing: i32) -> gtk::Box {
    gtk::Box::new(Orientation::Horizontal, spacing)
}

pub fn icon_button(icon: &str, hint: &str) -> gtk::Button {
    let btn = gtk::Button::from_icon_name(Some(icon), gtk::IconSize::Button);
    btn.set_tooltip_text(Some(hint));
    if let Some(accessible) = btn.accessible() {
        accessible.set_name(hint);
    }
    btn
}

pub fn action(text: &str, icon: &str, hint: &str) -> gtk::Button {
    let w = gtk::Button::with_label(text);
    let image = gtk::Image::from_icon_name(Some(icon), gtk::IconSize::Button);
    image.set_margin_end(4);
    w.set_image(Some(&image));
    w.set_always_show_image(true);
    w.set_tooltip_text(Some(hint));
    w
}

pub fn combo(max_chars: i32) -> gtk::ComboBoxText {
    let c = gtk::ComboBoxText::new();
    c.set_hexpand(true);
    c.set_popup_fixed_width(false);
    for renderer in c.cells() {
        if let Ok(text) = renderer.downcast::<gtk::CellRendererText>() {
            text.set_ellipsize(pango::EllipsizeMode::End);
            text.set_max_width_chars(max_chars);
            text.set_width_chars(7);
        }
    }
    c
}

pub fn field(text: &str, placeholder: &str) -> gtk::Entry {
    let w = gtk::Entry::new();
    w.set_text(text);
    w.set_placeholder_text(Some(placeholder));
    w.set_hexpand(true);
    w
}

pub fn form_row(grid: &gtk::Grid, i: i32, text: &str, widget: &impl IsA<gtk::Widget>) {
    let caption = gtk::Label::with_mnemonic(text);
    caption.set_xalign(0.);
    caption.set_mnemonic_widget(Some(widget));
    caption.set_halign(Align::Start);
    grid.attach(&caption, 0, i, 1, 1);
    grid.attach(widget, 1, i, 1, 1);
}

pub fn form() -> gtk::Grid {
    let grid = gtk::Grid::new();
    grid.set_row_spacing(10);
    grid.set_column_spacing(16);
    grid.set_hexpand(true);
    grid
}

pub fn editor(editable: bool) -> gtk::TextView {
    let view = gtk::TextView::new();
    view.set_wrap_mode(gtk::WrapMode::WordChar);
    view.set_editable(editable);
    view.set_left_margin(16);
    view.set_right_margin(16);
    view.set_top_margin(14);
    view.set_bottom_margin(14);
    view.set_pixels_below_lines(2);
    view
}

pub fn buffer(view: &gtk::TextView) -> gtk::TextBuffer {
    view.buffer().expect("GtkTextView owns its default buffer")
}

pub fn content(view: &gtk::TextView) -> String {
    let buf = buffer(view);
    buf.text(&buf.start_iter(), &buf.end_iter(), false)
        .map(|s| s.to_string())
        .unwrap_or_default()
}

pub fn scroll(view: &impl IsA<gtk::Widget>, height: i32) -> gtk::ScrolledWindow {
    let pane = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    pane.set_shadow_type(gtk::ShadowType::In);
    pane.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Automatic);
    pane.set_min_content_height(height);
    pane.set_hexpand(true);
    pane.set_vexpand(true);
    pane.add(view);
    pane
}

pub fn dialog(parent: &impl IsA<gtk::Window>, name: &str, ok: &str) -> gtk::Dialog {
    let dialog = gtk::Dialog::with_buttons(
        Some(name),
        Some(parent),
        gtk::DialogFlags::MODAL | gtk::DialogFlags::DESTROY_WITH_PARENT,
        &[("Отмена", ResponseType::Cancel), (ok, ResponseType::Ok)],
    );
    dialog.set_default_response(ResponseType::Ok);
    if let Some(btn) = dialog.widget_for_response(ResponseType::Ok) {
        btn.style_context().add_class("suggested-action");
    }
    dialog.content_area().set_margin(14);
    dialog.content_area().set_spacing(12);
    dialog
}

pub fn confirm(parent: &impl IsA<gtk::Window>, title: &str, info: &str, proceed: &str) -> bool {
    let dlg = gtk::MessageDialog::new(
        Some(parent),
        gtk::DialogFlags::MODAL | gtk::DialogFlags::DESTROY_WITH_PARENT,
        gtk::MessageType::Question,
        gtk::ButtonsType::None,
        title,
    );
    dlg.set_secondary_text(Some(info));
    dlg.add_buttons(&[
        ("Отмена", ResponseType::Cancel),
        (proceed, ResponseType::Ok),
    ]);
    dlg.set_default_response(ResponseType::Cancel);
    let ok = dlg.run() == ResponseType::Ok;
    dlg.close();
    ok
}

pub fn error(parent: &impl IsA<gtk::Window>, text: &str) {
    let dlg = gtk::MessageDialog::new(
        Some(parent),
        gtk::DialogFlags::MODAL | gtk::DialogFlags::DESTROY_WITH_PARENT,
        gtk::MessageType::Error,
        gtk::ButtonsType::Close,
        text,
    );
    dlg.run();
    dlg.close();
}

pub fn restore_size(window: &impl IsA<gtk::Window>, saved: &Geometry, min: (i32, i32)) {
    let display = gdk::Display::default();
    let area = display
        .and_then(|d| {
            d.monitor_at_point(saved.x, saved.y)
                .or_else(|| d.primary_monitor())
        })
        .map(|m| m.workarea());
    if let Some(area) = area {
        let width = saved.width.clamp(min.0, (area.width() - 30).max(min.0));
        let height = saved.height.clamp(min.1, (area.height() - 70).max(min.1));
        window.set_default_size(width, height);
        let x = area.x();
        let y = area.y();
        window.move_(
            saved.x.clamp(x, x + (area.width() - width).max(0)),
            saved.y.clamp(y, y + (area.height() - height - 40).max(0)),
        );
    } else {
        window.set_default_size(
            saved.width.clamp(min.0, 2200),
            saved.height.clamp(min.1, 1400),
        );
    }
}

pub fn remember_size(window: &impl IsA<gtk::Window>, geometry: &mut Geometry) {
    let (width, height) = window.size();
    if window.as_ref().is_visible() && !window.is_maximized() && width >= 420 && height >= 280 {
        (geometry.width, geometry.height) = (width, height);
        // Wayland does not expose desktop coordinates.
        if std::env::var_os("WAYLAND_DISPLAY").is_none() {
            (geometry.x, geometry.y) = window.position();
        }
    }
}
