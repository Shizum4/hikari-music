// the modules page in settings, add one by its link, switch it on or off, set its options or remove it, and looks stay on the phone

use super::settings::{action_pill, card_group, page_title, row_divider, section_title};
use super::Shell;
use crate::gfx::Color;
use crate::theme::{bold, font, TEXT, TEXT_SECONDARY, TEXT_TERTIARY};
use crate::ui::{col, div, icon, id, id_at, id_pair, row, text, El, Ui};
use crate::widgets::{hover, text_field, toggle_switch, TextFieldOpts};
use mochy_core::modules::{Module, StoreEntry};

#[derive(Default)]
pub(crate) struct ModulesUi {
    pub list: Vec<Module>,
    pub asked: bool,
    link: String,
    pub adding: bool,
    // the module whose page is open in the list, and the text fields' values while they're typed
    open: Option<String>,
    drafts: std::collections::HashMap<(String, String), String>,
    // the store, read once from its index when the page first opens, with the search, the filter chip and how many rows are showing
    pub store: Option<Result<Vec<StoreEntry>, String>>,
    pub(super) store_asked: bool,
    query: String,
    filter: usize,
    shown: usize,
}

const STORE_FILTERS: [&str; 3] = ["All", "Works here", "Phone only"];
const STORE_PAGE: usize = 12;

pub(super) fn render<'a>(shell: &mut Shell, ui: &mut Ui) -> El<'a> {
    if !shell.modules.asked {
        shell.modules.asked = true;
        shell.backend.modules();
    }
    let add = id("mod-add");
    let zip_btn = id("mod-zip");
    let (field, _, submitted) = text_field(ui, id("mod-link"), &mut shell.modules.link, TextFieldOpts { placeholder: "Paste a module URL or .zip link", max_len: 300, icon: Some("link"), ..TextFieldOpts::default() });
    let ready = !shell.modules.link.trim().is_empty() && !shell.modules.adding;
    if (ui.clicked(add) || submitted) && ready {
        shell.modules.adding = true;
        shell.backend.module_add(shell.modules.link.trim().to_string());
        shell.modules.link.clear();
    }
    if ui.clicked(zip_btn) && !shell.modules.adding {
        shell.modules.adding = true;
        shell.backend.module_pick_file();
    }
    let label = if shell.modules.adding { "Adding..." } else { "Add" };
    let adder = card_group().pad(14.0, 14.0, 14.0, 14.0).gap(10.0).child(
        row()
            .gap(10.0)
            .child(div().grow(1.0).min_w(0.0).child(field))
            .child(action_pill(ui, add, label, false, ready))
            .child(action_pill(ui, zip_btn, "Import .zip", false, false)),
    );

    let mut page = col().w_full().child(page_title("Modules")).child(adder);
    let mut store_head = row().gap(10.0).align_center();
    if let Some(art) = shell.nova_art.as_ref() {
        store_head = store_head.child(crate::ui::image(art.boxed).size(46.0, 46.0).no_shrink());
    }
    page = page.child(store_head.child(section_title("Store"))).child(store_view(shell, ui));
    let modules = shell.modules.list.clone();
    if modules.is_empty() {
        return page.child(text("beta unstable", font(12.5, TEXT_TERTIARY).line_height(1.4)).margin(12.0, 0.0, 0.0, 8.0));
    }
    page = page.child(section_title("Added"));
    let mut group = card_group();
    for (i, m) in modules.iter().enumerate() {
        if i > 0 {
            group = group.child(row_divider());
        }
        group = group.child(module_row(shell, ui, m, i));
    }
    page.child(group)
}

fn module_row<'a>(shell: &mut Shell, ui: &mut Ui, m: &Module, i: usize) -> El<'a> {
    let me = id_at("mod-row", i);
    let toggle = id_at("mod-on", i);
    if ui.clicked(toggle) {
        let mut next = m.clone();
        next.enabled = !next.enabled;
        shell.backend.module_save(next);
    } else if ui.clicked(me) {
        shell.modules.open = if shell.modules.open.as_deref() == Some(m.id.as_str()) { None } else { Some(m.id.clone()) };
    }
    let lit = hover(ui, me);
    let letter: String = m.name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
    let badge = row().size(40.0, 40.0).radius(12.0).center().no_shrink().bg(Color::WHITE).child(text(letter, bold(17.0, Color::BLACK)));
    let mut chips = row().gap(6.0);
    for (on, label) in [(m.plays_songs(), "Songs"), (m.has_lyrics(), "Lyrics"), (m.resources.iter().any(|r| r == "metadata"), "Song info"), (m.has_shader(), "Shader")] {
        if on {
            chips = chips.child(row().px(8.0).py(2.0).radius(999.0).bg(Color::WHITE.with_alpha(0.1)).child(text(label, bold(11.0, TEXT_SECONDARY))));
        }
    }
    let head = row()
        .id(me)
        .w_full()
        .px(14.0)
        .py(12.0)
        .gap(14.0)
        .radius(20.0)
        .align_center()
        .bg(Color::WHITE.with_alpha(0.04 * lit))
        .child(badge)
        .child(col().grow(1.0).min_w(0.0).gap(5.0).child(row().gap(8.0).align_center().child(text(m.name.clone(), bold(14.5, TEXT).lines(1))).child(text(format!("v{}", m.version), font(12.0, TEXT_TERTIARY)))).child(chips))
        .child(div().id(toggle).child(toggle_switch(ui, toggle, m.enabled)));
    let open = shell.modules.open.as_deref() == Some(m.id.as_str());
    if !open {
        return head;
    }
    let remove = id_at("mod-remove", i);
    if ui.clicked(remove) {
        shell.backend.module_remove(m.id.clone());
        shell.modules.open = None;
    }
    let mut details = col().w_full().gap(10.0).pad(0.0, 16.0, 14.0, 68.0);
    if !m.description.is_empty() {
        details = details.child(text(m.description.clone(), font(13.0, TEXT_SECONDARY).line_height(1.4)));
    }
    let who = m.author.clone().map(|a| format!("By {a} · {}", m.base)).unwrap_or_else(|| m.base.clone());
    details = details.child(text(who, font(12.0, TEXT_TERTIARY).lines(1)));
    for (k, setting) in m.settings.iter().enumerate() {
        details = details.child(setting_row(shell, ui, m, setting, i, k));
    }
    details = details.child(row().child(action_pill(ui, remove, "Remove", true, false)));
    col().w_full().child(head).child(details)
}

// one of a module's options, a row of choices, a switch or a line to type in
fn setting_row<'a>(shell: &mut Shell, ui: &mut Ui, m: &Module, s: &mochy_core::modules::Setting, i: usize, k: usize) -> El<'a> {
    let value = m.values.get(&s.key).cloned().unwrap_or_else(|| s.default.clone());
    let save = |shell: &mut Shell, v: String| {
        let mut next = m.clone();
        next.values.insert(s.key.clone(), v);
        shell.backend.module_save(next);
    };
    let title = text(s.label.clone(), bold(13.0, TEXT));
    match s.kind.as_str() {
        "select" => {
            let mut chips = row().gap(6.0).wrap();
            for (o, option) in s.options.iter().enumerate() {
                let me = id_pair("mod-opt", i * 64 + k, o);
                if ui.clicked(me) && *option != value {
                    save(shell, option.clone());
                }
                let on = *option == value;
                let lit = hover(ui, me);
                chips = chips.child(row().id(me).px(12.0).py(6.0).radius(999.0).bg(if on { Color::WHITE } else { Color::WHITE.with_alpha(0.08 + 0.06 * lit) }).child(text(option.clone(), bold(12.0, if on { Color::BLACK } else { TEXT }))));
            }
            col().gap(6.0).child(title).child(chips)
        }
        "toggle" => {
            let me = id_pair("mod-flag", i, k);
            let on = value == "true";
            if ui.clicked(me) {
                save(shell, (!on).to_string());
            }
            row().id(me).w_full().align_center().justify_between().child(title).child(toggle_switch(ui, me, on))
        }
        _ => {
            let key = (m.id.clone(), s.key.clone());
            let draft = shell.modules.drafts.entry(key.clone()).or_insert_with(|| value.clone());
            let (field, _, submitted) = text_field(ui, id_pair("mod-text", i, k), draft, TextFieldOpts { placeholder: "", max_len: 200, ..TextFieldOpts::default() });
            if submitted {
                let v = draft.clone();
                save(shell, v);
            }
            col().gap(6.0).child(title).child(field).child(row().gap(4.0).child(icon("check", 11.0, TEXT_TERTIARY)).child(text("Press return to save", font(11.5, TEXT_TERTIARY))))
        }
    }
}

// the store, the phone's catalogue with a search, a filter and a row for each module, a button that adds it and a note for the ones that only change the phone
fn store_view<'a>(shell: &mut Shell, ui: &mut Ui) -> El<'a> {
    if !shell.modules.store_asked {
        shell.modules.store_asked = true;
        shell.backend.module_store();
    }
    let failed = match &shell.modules.store {
        None => return text("Opening the store...", font(13.0, TEXT_SECONDARY)).margin(4.0, 0.0, 8.0, 14.0),
        Some(Err(message)) => Some(message.clone()),
        Some(Ok(_)) => None,
    };
    if let Some(message) = failed {
        let again = id("mod-store-retry");
        if ui.clicked(again) {
            shell.modules.store = None;
            shell.modules.store_asked = false;
        }
        return col().w_full().gap(10.0).child(text(message, font(13.0, TEXT_SECONDARY))).child(row().child(action_pill(ui, again, "Try again", false, false)));
    }
    let entries = match &shell.modules.store {
        Some(Ok(list)) => list.clone(),
        _ => Vec::new(),
    };
    let (search, _, _) = text_field(ui, id("mod-search"), &mut shell.modules.query, TextFieldOpts { placeholder: "Search the store", max_len: 80, icon: Some("search"), ..TextFieldOpts::default() });
    let mut chips = row().gap(8.0).wrap();
    for (i, label) in STORE_FILTERS.iter().enumerate() {
        let me = id_at("mod-chip", i);
        if ui.clicked(me) && shell.modules.filter != i {
            shell.modules.filter = i;
            shell.modules.shown = STORE_PAGE;
        }
        chips = chips.child(action_pill(ui, me, *label, false, shell.modules.filter == i));
    }
    if shell.modules.shown == 0 {
        shell.modules.shown = STORE_PAGE;
    }
    let query = shell.modules.query.trim().to_lowercase();
    let filter = shell.modules.filter;
    let installed: Vec<String> = shell.modules.list.iter().map(|m| m.id.clone()).collect();
    let matching: Vec<&StoreEntry> = entries
        .iter()
        .filter(|e| match filter {
            1 => e.works_here(),
            2 => !e.works_here(),
            _ => true,
        })
        .filter(|e| query.is_empty() || e.name.to_lowercase().contains(&query) || e.author.to_lowercase().contains(&query) || e.description.to_lowercase().contains(&query))
        .collect();
    let scale = 2.0;
    let mut group = card_group();
    for (i, e) in matching.iter().take(shell.modules.shown).enumerate() {
        if i > 0 {
            group = group.child(row_divider());
        }
        let get = id_at("mod-get", i);
        let added = installed.iter().any(|id| *id == format!("zip.{}", e.module_id));
        if ui.clicked(get) && e.works_here() && !added && !shell.modules.adding {
            shell.modules.adding = true;
            shell.backend.module_add(e.zip.clone());
        }
        let art = e.icon.as_deref().or(e.preview.as_deref()).and_then(|u| shell.images.get(&shell.backend, u, 48.0, 48.0, scale));
        let tile = match art {
            Some(img) => crate::ui::image(img).size(48.0, 48.0).radius(13.0).no_shrink(),
            None => {
                let letter: String = e.name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                row().size(48.0, 48.0).radius(13.0).center().no_shrink().bg(Color::WHITE).child(text(letter, bold(18.0, Color::BLACK)))
            }
        };
        let button = if added {
            row().px(14.0).py(7.0).radius(999.0).bg(Color::WHITE.with_alpha(0.07)).child(text("Added", bold(13.0, TEXT_SECONDARY)))
        } else if e.works_here() {
            action_pill(ui, get, "Get", false, true)
        } else {
            row().px(14.0).py(7.0).radius(999.0).bg(Color::WHITE.with_alpha(0.07)).child(text("Phone only", bold(13.0, TEXT_TERTIARY)))
        };
        group = group.child(
            row()
                .w_full()
                .px(14.0)
                .py(12.0)
                .gap(14.0)
                .align_center()
                .child(tile)
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(3.0)
                        .child(row().gap(8.0).align_center().child(text(e.name.clone(), bold(14.5, TEXT).lines(1))).child(text(format!("v{}", e.version), font(12.0, TEXT_TERTIARY))))
                        .child(text(format!("By {}", e.author), font(12.0, TEXT_TERTIARY).lines(1)))
                        .child(text(e.description.clone(), font(12.5, TEXT_SECONDARY).lines(2))),
                )
                .child(button),
        );
    }
    let more_id = id("mod-more");
    let has_more = matching.len() > shell.modules.shown;
    if ui.clicked(more_id) {
        shell.modules.shown += STORE_PAGE;
    }
    let count = matching.len();
    col()
        .w_full()
        .gap(12.0)
        .child(search)
        .child(chips)
        .child(text(format!("{count} modules"), font(12.5, TEXT_TERTIARY)))
        .child(group)
        .child_if(has_more, || row().child(action_pill(ui, more_id, "Show more", false, false)))
        .child_if(matching.is_empty(), || text("Nothing here matches.", font(13.0, TEXT_SECONDARY)))
}
