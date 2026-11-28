use std::path::PathBuf;

/// Hikari Music's cache root, `$XDG_CACHE_HOME/hikari-music`, falling back to the temp dir.
pub(crate) fn root() -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("hikari-music")
}

/// A provider's own cache folder, named by its slug.
pub(crate) fn dir(slug: &str) -> PathBuf {
    root().join(slug)
}
