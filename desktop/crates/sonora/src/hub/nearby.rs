use std::{
    io::{self, BufRead as _, Write as _},
    path::PathBuf,
    sync::Arc,
    time::Duration,
};

use anyhow::{Context as _, Result, bail, ensure};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use ring::{
    aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey},
    hmac,
    rand::{SecureRandom as _, SystemRandom},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    net::{TcpListener, TcpStream, UdpSocket},
    time::{sleep, timeout},
};

use super::{
    blocking, protocol,
    store::{ProfileStore as _, VaultStore},
};

const PORT: u16 = 18797;
const MAX_BYTES: usize = 8 * 1024 * 1024;
const DOMAIN: &[u8] = b"hikari-music-library-v1";

#[derive(Deserialize, Serialize)]
struct Config {
    code: String,
    profile: String,
    #[serde(default)]
    addresses: Vec<String>,
}

struct Peer {
    key: LessSafeKey,
    profile: String,
    discovery_key: hmac::Key,
    store: VaultStore,
    spotify_credentials: PathBuf,
}

fn vault_root() -> PathBuf {
    dirs::state_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("hikari-music")
}

fn config_path() -> Result<PathBuf> {
    Ok(dirs::config_dir()
        .context("no per-user configuration directory")?
        .join("hikari-music")
        .join("peer-sync.json"))
}

pub(super) fn configure(addresses: Vec<String>) -> Result<()> {
    let root = vault_root();
    let profiles: Value = serde_json::from_reader(
        std::fs::File::open(root.join("profiles.json"))
            .context("Open Hikari Music and select the profile first")?,
    )?;
    let id = profiles["current"]
        .as_str()
        .context("no active Hikari Music profile")?;
    let library = root.join("library");
    let tx = profile_vault::Transaction::open(&library)?;
    let doc = if let Some(doc) = tx.read::<Value>(id)? {
        doc
    } else {
        let name = profiles["profiles"]
            .as_array()
            .and_then(|entries| entries.iter().find(|entry| entry["id"] == id))
            .and_then(|entry| entry["name"].as_str())
            .unwrap_or("Me");
        let document = state::vault::doc::ProfileDoc::new(name, 0);
        tx.write(id, &document)?;
        serde_json::to_value(document)?
    };
    let profile = protocol::profile_id(&doc)
        .context("invalid active library")?
        .to_owned();
    drop(tx);

    eprintln!("Paste the pairing code from Hikari Music and press Enter.");
    let mut input = String::new();
    io::stdin().lock().read_line(&mut input)?;
    let code = input.trim().to_owned();
    ensure!(
        URL_SAFE_NO_PAD
            .decode(&code)
            .is_ok_and(|key| key.len() == 32),
        "invalid Hikari Music pairing code"
    );
    let config = Config {
        code,
        profile,
        addresses,
    };
    let path = config_path()?;
    let parent = path.parent().context("invalid configuration directory")?;
    std::fs::create_dir_all(parent)?;
    let mut output = tempfile::NamedTempFile::new_in(parent)?;
    serde_json::to_writer(&mut output, &config)?;
    output.flush()?;
    output.persist(path)?;
    eprintln!("Restart Hikari Music to start direct library sync.");
    Ok(())
}

pub(super) async fn run() -> Result<()> {
    let root = vault_root();
    let path = config_path()?;
    let raw = match blocking(move || Ok(std::fs::read(path))).await? {
        Ok(raw) => raw,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    let config: Config = serde_json::from_slice(&raw).context("invalid peer-sync.json")?;
    ensure!(
        protocol::valid_id(&config.profile),
        "invalid peer sync profile ID"
    );
    let code = URL_SAFE_NO_PAD
        .decode(config.code)
        .context("invalid peer sync code")?;
    let key = UnboundKey::new(&AES_256_GCM, &code)
        .map_err(|_| anyhow::anyhow!("invalid peer sync code length"))?;
    let peer = Arc::new(Peer {
        key: LessSafeKey::new(key),
        profile: config.profile,
        discovery_key: hmac::Key::new(hmac::HMAC_SHA256, &code),
        store: VaultStore {
            dir: root.join("library"),
            schema: Arc::new(protocol::validator()?),
        },
        spotify_credentials: music::spotify::AuthConfig::from_env().file(),
    });
    let incoming = listen(peer.clone());
    let discovery = answer_discovery(peer.clone());
    let outgoing = async {
        loop {
            let mut hosts = config.addresses.clone();
            if let Ok(discovered) = discover(&peer.discovery_key).await {
                hosts.extend(discovered);
            }
            hosts.sort_unstable();
            hosts.dedup();
            for host in hosts.iter().filter(|host| !host.is_empty()).take(16) {
                if let Ok(Err(error)) =
                    timeout(Duration::from_secs(8), dial(peer.clone(), host)).await
                {
                    log::debug!("Direct library sync: {error:#}");
                }
            }
            sleep(Duration::from_secs(5)).await;
        }
    };
    tokio::select! {
        result = incoming => result,
        _ = async {
            if let Err(error) = discovery.await {
                log::debug!("Direct library discovery: {error:#}");
            }
            std::future::pending::<()>().await;
        } => Ok(()),
        _ = outgoing => Ok(()),
    }
}

async fn answer_discovery(peer: Arc<Peer>) -> Result<()> {
    let socket = UdpSocket::bind(("0.0.0.0", PORT)).await?;
    let mut packet = [0; 65];
    loop {
        let (size, source) = socket.recv_from(&mut packet).await?;
        if size != 64 || peer.check_mode().is_err() {
            continue;
        }
        let challenge = &packet[..32];
        let request = [DOMAIN, b"/probe", challenge].concat();
        if hmac::verify(&peer.discovery_key, &request, &packet[32..64]).is_ok() {
            let reply = [DOMAIN, b"/reply", challenge].concat();
            let tag = hmac::sign(&peer.discovery_key, &reply);
            socket.send_to(tag.as_ref(), source).await?;
        }
    }
}

async fn discover(key: &hmac::Key) -> Result<Vec<String>> {
    let socket = UdpSocket::bind(("0.0.0.0", 0)).await?;
    socket.set_broadcast(true)?;
    let challenge = random::<32>()?;
    let request = [DOMAIN, b"/probe", &challenge].concat();
    let signed = [challenge.as_slice(), hmac::sign(key, &request).as_ref()].concat();
    socket.send_to(&signed, ("255.255.255.255", PORT)).await?;
    let reply = [DOMAIN, b"/reply", &challenge].concat();
    let mut peers = Vec::new();
    let until = tokio::time::Instant::now() + Duration::from_millis(350);
    let mut packet = [0; 33];
    while let Ok(Ok((size, source))) =
        tokio::time::timeout_at(until, socket.recv_from(&mut packet)).await
    {
        if size == 32 && hmac::verify(key, &reply, &packet[..32]).is_ok() {
            let address = source.ip().to_string();
            if !peers.contains(&address) && !is_local(source.ip()) {
                peers.push(address);
                if peers.len() == 16 {
                    break;
                }
            }
        }
    }
    Ok(peers)
}

fn is_local(address: std::net::IpAddr) -> bool {
    if address.is_loopback() {
        return true;
    }
    std::net::UdpSocket::bind(("0.0.0.0", 0))
        .and_then(|socket| {
            socket
                .connect((address, PORT))
                .and_then(|()| socket.local_addr())
        })
        .is_ok_and(|local| local.ip() == address)
}

impl Peer {
    fn check_mode(&self) -> Result<()> {
        ensure!(
            !self.spotify_credentials.is_file()
                && state::vault::account_mode() != Some(music::youtube::account::AccountMode::Full),
            "Direct library sync is paused in full account mode"
        );
        Ok(())
    }

    async fn document(self: Arc<Self>) -> Result<Value> {
        blocking(move || {
            self.check_mode()?;
            self.store
                .document(&self.profile)?
                .context("local sync profile was not found")
        })
        .await
    }

    async fn merge(self: Arc<Self>, mut incoming: Value) -> Result<Value> {
        blocking(move || {
            self.check_mode()?;
            let local = self
                .store
                .document(&self.profile)?
                .context("local sync profile was not found")?;
            let fields = incoming.as_object_mut().context("invalid peer library")?;
            fields.insert("profile".into(), local["profile"].clone());
            ensure!(
                protocol::valid_doc(&self.store.schema, &incoming),
                "invalid peer library"
            );
            self.store.update(&self.profile, incoming)
        })
        .await
    }
}

async fn listen(peer: Arc<Peer>) -> Result<()> {
    let listener = match TcpListener::bind(("[::]".parse::<std::net::IpAddr>()?, PORT)).await {
        Ok(listener) => listener,
        Err(_) => TcpListener::bind(("0.0.0.0", PORT)).await?,
    };
    loop {
        let (socket, _) = listener.accept().await?;
        if let Ok(Err(error)) = timeout(Duration::from_secs(8), reply(peer.clone(), socket)).await {
            log::debug!("Incoming direct library sync: {error:#}");
        }
    }
}

async fn dial(peer: Arc<Peer>, host: &str) -> Result<()> {
    peer.check_mode()?;
    let mut socket = TcpStream::connect((host, PORT)).await?;
    let mut challenge = [0; 32];
    socket.read_exact(&mut challenge).await?;
    let local = peer.clone().document().await?;
    let request = json!({"revision": revision(&local)});
    write_doc(&mut socket, &peer.key, &challenge, 3, &request).await?;
    let response = read_doc(&mut socket, &peer.key, &challenge, 4, 128).await?;
    if response["unchanged"] == true {
        return Ok(());
    }
    write_doc(&mut socket, &peer.key, &challenge, 1, &local).await?;
    let incoming = read_doc(&mut socket, &peer.key, &challenge, 2, MAX_BYTES).await?;
    peer.merge(incoming).await?;
    Ok(())
}

async fn reply(peer: Arc<Peer>, mut socket: TcpStream) -> Result<()> {
    peer.check_mode()?;
    let challenge = random::<32>()?;
    socket.write_all(&challenge).await?;
    let request = read_doc(&mut socket, &peer.key, &challenge, 3, 128).await?;
    let local = peer.clone().document().await?;
    let unchanged = request["revision"] == revision(&local);
    let response = json!({"unchanged": unchanged});
    write_doc(&mut socket, &peer.key, &challenge, 4, &response).await?;
    if unchanged {
        return Ok(());
    }
    let incoming = read_doc(&mut socket, &peer.key, &challenge, 1, MAX_BYTES).await?;
    let local = peer.clone().merge(incoming).await?;
    write_doc(&mut socket, &peer.key, &challenge, 2, &local).await
}

fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0; N];
    if SystemRandom::new().fill(&mut bytes).is_err() {
        bail!("could not generate secure random bytes");
    }
    Ok(bytes)
}

fn associated_data(challenge: &[u8; 32], direction: u8) -> Vec<u8> {
    [DOMAIN, challenge.as_slice(), &[direction]].concat()
}

fn revision(doc: &Value) -> String {
    let mut library = doc.clone();
    if let Some(fields) = library.as_object_mut() {
        fields.remove("profile");
    }
    protocol::revision(&library)
}

async fn read_doc(
    socket: &mut TcpStream,
    key: &LessSafeKey,
    challenge: &[u8; 32],
    direction: u8,
    limit: usize,
) -> Result<Value> {
    let size = socket.read_u32().await? as usize;
    ensure!(
        (16..=limit + 16).contains(&size),
        "peer library exceeds the frame limit"
    );
    let mut nonce = [0; 12];
    socket.read_exact(&mut nonce).await?;
    let mut bytes = vec![0; size];
    socket.read_exact(&mut bytes).await?;
    let plaintext = key
        .open_in_place(
            Nonce::assume_unique_for_key(nonce),
            Aad::from(associated_data(challenge, direction)),
            &mut bytes,
        )
        .map_err(|_| anyhow::anyhow!("peer library authentication failed"))?;
    Ok(serde_json::from_slice(plaintext)?)
}

async fn write_doc(
    socket: &mut TcpStream,
    key: &LessSafeKey,
    challenge: &[u8; 32],
    direction: u8,
    doc: &Value,
) -> Result<()> {
    let mut bytes = serde_json::to_vec(doc)?;
    ensure!(
        bytes.len() <= MAX_BYTES,
        "peer library exceeds the frame limit"
    );
    let nonce = random::<12>()?;
    key.seal_in_place_append_tag(
        Nonce::assume_unique_for_key(nonce),
        Aad::from(associated_data(challenge, direction)),
        &mut bytes,
    )
    .map_err(|_| anyhow::anyhow!("could not encrypt peer library"))?;
    socket.write_u32(bytes.len() as u32).await?;
    socket.write_all(&nonce).await?;
    socket.write_all(&bytes).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn android_fixture_authenticates_only_in_its_original_direction() {
        let code = std::array::from_fn::<_, 32, _>(|i| i as u8);
        let key = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &code).unwrap());
        let challenge = std::array::from_fn(|i| (i + 32) as u8);
        let nonce = std::array::from_fn(|i| (i + 64) as u8);
        let frame = [
            153, 155, 216, 1, 28, 13, 250, 20, 229, 23, 74, 229, 196, 24, 54, 247, 176, 233, 173,
            236, 182, 5, 113,
        ];
        let mut request = frame;
        assert_eq!(
            key.open_in_place(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(associated_data(&challenge, 1)),
                &mut request,
            )
            .unwrap(),
            br#"{"v":1}"#,
        );
        let mut response = frame;
        assert!(
            key.open_in_place(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(associated_data(&challenge, 2)),
                &mut response,
            )
            .is_err()
        );
    }
}
