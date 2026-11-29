mod chrome;
mod root;
mod screens;
mod shared;
mod shells;

pub use root::Root;
use screens::artist::ArtistView;
use screens::detail::DetailView;
use screens::downloads::DownloadsView;
use screens::genre::GenreView;
use screens::history::HistoryView;
use screens::home::HomeView;
pub use screens::library::LibraryView;
pub use screens::settings::SettingsView;
use screens::song::SongView;
use screens::user::UserView;
use shared::adaptive::Adaptive;
use shells::fullscreen::FullscreenView;

/// Opens search with a query supplied by a music link.
pub fn prefill_search(query: String, cx: &mut gpui::App) {
    router::navigate(router::Destination::Search, cx);
    if let Some(field) = screens::search::SearchField::get(cx) {
        field.update(cx, |field, cx| field.set_text(query, cx));
    }
}
