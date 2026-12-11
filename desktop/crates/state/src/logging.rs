use std::path::PathBuf;

const FILE: &str = "hikari-music.log";

pub fn log_file() -> Option<PathBuf> {
    let root = dirs::state_dir().or_else(dirs::cache_dir)?;

    Some(root.join("hikari-music").join(FILE))
}
