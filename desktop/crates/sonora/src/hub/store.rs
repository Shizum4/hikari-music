//! Map sync UUIDs to the vault's local profile documents.

use std::{collections::BTreeMap, io, path::PathBuf, sync::Arc};

use anyhow::{Context as _, Result, bail};
use profile_vault::Transaction;
use serde::Serialize;
use serde_json::Value;

use super::protocol;

#[derive(Serialize)]
pub(super) struct ProfileSummary {
    id: String,
    name: String,
    photo: String,
    at: u64,
    rev: String,
}

/// Blocking interface. HTTP handlers call it off the async executor.
pub(super) trait ProfileStore: Send + Sync + 'static {
    fn profiles(&self) -> Result<Vec<ProfileSummary>>;
    fn document(&self, id: &str) -> Result<Option<Value>>;
    fn update(&self, id: &str, incoming: Value) -> Result<Value>;
}

pub(super) struct VaultStore {
    pub dir: PathBuf,
    pub schema: Arc<jsonschema::Validator>,
}

impl VaultStore {
    /// Hold the same write lock the GUI takes, from UUID lookup through replacement.
    fn documents(&self, tx: &Transaction<'_>) -> Result<BTreeMap<String, (String, Value)>> {
        let mut docs = BTreeMap::new();
        for local in tx.ids()? {
            let Some(doc) = tx.read::<Value>(&local)? else {
                continue;
            };
            let id = protocol::profile_id(&doc).context("invalid profile ID in vault")?;
            if docs.insert(id.to_owned(), (local, doc)).is_some() {
                bail!("duplicate sync ID in profile vault");
            }
        }
        Ok(docs)
    }

    fn check_stored(&self, doc: &Value) -> Result<()> {
        if !protocol::valid_doc(&self.schema, doc) {
            bail!("stored profile does not match the sync schema");
        }
        Ok(())
    }
}

impl ProfileStore for VaultStore {
    fn profiles(&self) -> Result<Vec<ProfileSummary>> {
        let tx = Transaction::open(&self.dir)?;
        self.documents(&tx)?
            .into_iter()
            .map(|(id, (_, doc))| {
                self.check_stored(&doc)?;
                Ok(ProfileSummary {
                    id,
                    name: doc["profile"]["name"].as_str().unwrap().to_owned(),
                    photo: doc["profile"]["photo"].as_str().unwrap().to_owned(),
                    at: doc["profile"]["at"].as_u64().unwrap(),
                    rev: protocol::revision(&doc),
                })
            })
            .collect()
    }

    fn document(&self, id: &str) -> Result<Option<Value>> {
        let tx = Transaction::open(&self.dir)?;
        let found = self.documents(&tx)?.remove(id).map(|(_, doc)| doc);
        if let Some(doc) = &found {
            self.check_stored(doc)?;
        }
        Ok(found)
    }

    fn update(&self, id: &str, incoming: Value) -> Result<Value> {
        let tx = Transaction::open(&self.dir)?;
        if let Some((local, stored)) = self.documents(&tx)?.remove(id) {
            self.check_stored(&stored)?;
            let merged = protocol::merge(&stored, &incoming);
            if merged != stored {
                tx.write(&local, &merged)?;
            }
            return Ok(merged);
        }

        // Never replace an unrelated profile occupying the proposed local ID.
        if tx.read::<Value>(id)?.is_some() {
            return Err(
                io::Error::new(io::ErrorKind::AlreadyExists, "local profile ID collision").into(),
            );
        }
        let merged = protocol::merge(&incoming, &incoming);
        tx.write(id, &merged)?;
        Ok(merged)
    }
}
