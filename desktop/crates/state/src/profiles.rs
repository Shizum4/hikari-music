//! Hikari Music's local profiles: a name and a photo each, like Hikari's. Kept in
//! `~/.local/state/hikari-music/profiles.json`; photos are copied next to it into `avatars/`.
//! Per-profile library data arrives in Phase 2 and keys on `Profiles::current_id`.

use std::path::{Path, PathBuf};

use gpui::Context;
use serde::{Deserialize, Serialize};

const FILE: &str = "profiles.json";
const AVATARS: &str = "avatars";
const DEFAULT_ID: &str = "default";
const DEFAULT_NAME: &str = "Me";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProfileEntry {
    pub id: String,
    pub name: String,
    /// A copy of the chosen photo inside the state directory, never the user's original.
    #[serde(default)]
    pub photo: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Stored {
    current: String,
    profiles: Vec<ProfileEntry>,
}

impl Default for Stored {
    fn default() -> Self {
        Self {
            current: DEFAULT_ID.to_owned(),
            profiles: vec![ProfileEntry {
                id: DEFAULT_ID.to_owned(),
                name: DEFAULT_NAME.to_owned(),
                photo: None,
            }],
        }
    }
}

pub struct Profiles {
    dir: PathBuf,
    stored: Stored,
}

impl Profiles {
    /// The standard place: `~/.local/state/hikari-music`.
    pub fn standard() -> Self {
        let dir = dirs::state_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("hikari-music");
        Self::load(dir)
    }

    /// Reads `dir/profiles.json`. A missing or unreadable file starts with one default profile,
    /// which is written straight away so the id stays stable.
    pub fn load(dir: PathBuf) -> Self {
        let read = std::fs::read_to_string(dir.join(FILE))
            .ok()
            .and_then(|text| serde_json::from_str::<Stored>(&text).ok())
            .filter(|stored| !stored.profiles.is_empty());
        let fresh = read.is_none();
        let mut stored = read.unwrap_or_default();
        if !stored.profiles.iter().any(|p| p.id == stored.current) {
            stored.current = stored.profiles[0].id.clone();
        }
        let this = Self { dir, stored };
        if fresh {
            this.save();
        }
        this
    }

    /// The id every per-profile store keys on.
    pub fn current_id(&self) -> &str {
        &self.stored.current
    }

    pub fn current(&self) -> &ProfileEntry {
        self.all()
            .iter()
            .find(|p| p.id == self.stored.current)
            .unwrap_or(&self.stored.profiles[0])
    }

    pub fn all(&self) -> &[ProfileEntry] {
        &self.stored.profiles
    }

    pub fn switch(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.stored.current == id || !self.all().iter().any(|p| p.id == id) {
            return;
        }
        self.stored.current = id.to_owned();
        self.changed(cx);
    }

    /// Adds a profile, makes it current and returns its id.
    pub fn add(&mut self, name: &str, photo: Option<&Path>, cx: &mut Context<Self>) -> String {
        let id = self.insert(name);
        self.set_photo(&id, photo);
        self.stored.current = id.clone();
        self.changed(cx);
        id
    }

    /// Renames a profile, and replaces its photo when `photo` is given.
    pub fn edit(&mut self, id: &str, name: &str, photo: Option<&Path>, cx: &mut Context<Self>) {
        let name = name.trim();
        if let Some(entry) = self.stored.profiles.iter_mut().find(|p| p.id == id)
            && !name.is_empty()
        {
            entry.name = name.to_owned();
        }
        self.set_photo(id, photo);
        self.changed(cx);
    }

    fn insert(&mut self, name: &str) -> String {
        let id = (1..)
            .map(|n| format!("p{n}"))
            .find(|id| !self.all().iter().any(|p| &p.id == id))
            .unwrap_or_default();
        let name = match name.trim() {
            "" => format!("Profile {}", self.all().len() + 1),
            name => name.to_owned(),
        };
        self.stored.profiles.push(ProfileEntry {
            id: id.clone(),
            name,
            photo: None,
        });
        id
    }

    /// Copies `photo` to `avatars/<id>.<ext>`. A failed copy keeps the old photo.
    fn set_photo(&mut self, id: &str, photo: Option<&Path>) {
        let Some(source) = photo else {
            return;
        };
        let ext = source
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("png")
            .to_ascii_lowercase();
        let target = self.dir.join(AVATARS).join(format!("{id}.{ext}"));
        let copied = std::fs::create_dir_all(self.dir.join(AVATARS))
            .and_then(|()| std::fs::copy(source, &target));
        match copied {
            Ok(_) => {
                if let Some(entry) = self.stored.profiles.iter_mut().find(|p| p.id == id) {
                    entry.photo = Some(target);
                }
            }
            Err(error) => log::warn!("profiles: cannot copy photo {}: {error}", source.display()),
        }
    }

    fn changed(&self, cx: &mut Context<Self>) {
        self.save();
        cx.notify();
    }

    /// Writes through a temp file and a rename, so a crash never leaves half a file.
    fn save(&self) {
        let write = || -> std::io::Result<()> {
            std::fs::create_dir_all(&self.dir)?;
            let temp = self.dir.join(format!("{FILE}.tmp"));
            std::fs::write(&temp, serde_json::to_vec_pretty(&self.stored)?)?;
            std::fs::rename(temp, self.dir.join(FILE))
        };
        if let Err(error) = write() {
            log::warn!("profiles: cannot save: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_run_writes_a_default_profile_that_survives_a_reload() {
        let dir = tempfile::tempdir().unwrap();
        let profiles = Profiles::load(dir.path().to_owned());
        assert_eq!(profiles.current_id(), DEFAULT_ID);
        assert!(dir.path().join(FILE).exists());

        let mut stored = profiles.stored.clone();
        let mut again = Profiles::load(dir.path().to_owned());
        assert_eq!(again.stored, stored);

        let id = again.insert("Shizu");
        again.stored.current = id.clone();
        again.save();
        stored = Profiles::load(dir.path().to_owned()).stored;
        assert_eq!(stored.current, "p1");
        assert_eq!(stored.profiles[1].name, "Shizu");
    }

    #[test]
    fn a_broken_file_falls_back_to_a_known_profile() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(FILE),
            r#"{"current":"gone","profiles":[{"id":"a","name":"A"}]}"#,
        )
        .unwrap();
        assert_eq!(Profiles::load(dir.path().to_owned()).current_id(), "a");
    }
}
