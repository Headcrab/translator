//! Searchable GTK list. Each row carries the stable *source* index so that
//! editing or deleting after filtering never mutates a different item.
use crate::widgets::{column, scroll};
use gtk::{glib, pango, prelude::*, ResponseType};
use std::{cell::RefCell, rc::Rc};

#[derive(Clone)]
pub(crate) struct Chooser {
    pub area: gtk::Box,
    pub search: gtk::SearchEntry,
    pub tree: gtk::TreeView,
    store: gtk::ListStore,
    model: gtk::TreeModelFilter,
}

impl Chooser {
    pub fn new(
        parent: &gtk::Dialog,
        activate: ResponseType,
        headings: &[&str],
        hint: &str,
    ) -> Self {
        let area = column(8);
        let search = gtk::SearchEntry::new();
        search.set_placeholder_text(Some(hint));
        area.pack_start(&search, false, false, 0);
        let store = gtk::ListStore::new(&[
            u32::static_type(),
            String::static_type(),
            String::static_type(),
            String::static_type(),
            String::static_type(),
            String::static_type(),
        ]);
        let model = gtk::TreeModelFilter::new(&store, None);
        let terms = Rc::new(RefCell::new(Vec::<String>::new()));
        let words = terms.clone();
        model.set_visible_func(move |m, it| {
            let terms = words.borrow();
            if terms.is_empty() {
                return true;
            }
            let haystack = m.value(it, 4).get::<String>().unwrap_or_default();
            terms.iter().all(|s| haystack.contains(s))
        });
        search.connect_changed(glib::clone!(@weak model => move |field| {
            *terms.borrow_mut() = field.text().to_lowercase().split_whitespace().map(str::to_owned).collect();
            model.refilter();
        }));
        let tree = gtk::TreeView::with_model(&model);
        tree.set_enable_search(false);
        tree.set_headers_clickable(false);
        tree.set_tooltip_column(5);
        tree.set_activate_on_single_click(false);
        for (i, heading) in headings.iter().enumerate() {
            let text = gtk::CellRendererText::new();
            text.set_ellipsize(pango::EllipsizeMode::End);
            text.set_padding(10, 6);
            let col = gtk::TreeViewColumn::new();
            col.set_title(heading);
            col.set_resizable(headings.len() > 1);
            col.set_min_width(if i == 0 { 120 } else { 80 });
            col.set_expand(i == 0 || (headings.len() == 2 && i == 1));
            col.set_sizing(gtk::TreeViewColumnSizing::Fixed);
            col.set_fixed_width(match i {
                0 => 215,
                1 => 150,
                _ => 105,
            });
            gtk::prelude::TreeViewColumnExt::pack_start(&col, &text, true);
            gtk::prelude::TreeViewColumnExt::add_attribute(&col, &text, "text", (i + 1) as i32);
            tree.append_column(&col);
        }
        tree.set_fixed_height_mode(true);
        tree.connect_row_activated(
            glib::clone!(@weak parent => move |_, _, _| parent.response(activate)),
        );
        search.connect_activate(glib::clone!(@weak tree => move |_| {
            if tree.selection().selected().is_none() {
                tree.selection().select_path(&gtk::TreePath::new_first());
            }
            tree.grab_focus();
        }));
        area.pack_start(&scroll(&tree, 135), true, true, 0);
        Self {
            area,
            search,
            tree,
            store,
            model,
        }
    }

    pub fn reset(&self) {
        self.store.clear();
    }

    pub fn append(&self, id: usize, name: &str, description: &str, extra: &str, details: &str) {
        let text = format!("{name}\n{description}\n{extra}\n{details}").to_lowercase();
        // GtkTreeView's tooltip-column is interpreted as Pango markup.
        let tooltip = glib::markup_escape_text(details).to_string();
        let one_line = |s: &str| s.replace(['\n', '\r', '\t'], " ");
        self.store.insert_with_values(
            None,
            &[
                (0, &(id as u32)),
                (1, &one_line(name)),
                (2, &one_line(description)),
                (3, &one_line(extra)),
                (4, &text),
                (5, &tooltip),
            ],
        );
    }

    pub fn select(&self, idx: usize) {
        let child = gtk::TreePath::from_indicesv(&[idx as i32]);
        if let Some(path) = self.model.convert_child_path_to_path(&child) {
            self.tree.selection().select_path(&path);
            self.tree
                .scroll_to_cell(Some(&path), gtk::TreeViewColumn::NONE, true, 0.5, 0.0);
        }
    }

    pub fn selected(&self) -> Option<usize> {
        let (model, it) = self.tree.selection().selected()?;
        model.value(&it, 0).get::<u32>().ok().map(|i| i as usize)
    }

    pub fn selected_name(&self) -> Option<String> {
        let (model, it) = self.tree.selection().selected()?;
        model.value(&it, 1).get::<String>().ok()
    }
}
