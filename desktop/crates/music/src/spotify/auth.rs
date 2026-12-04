use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::TcpListener;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, anyhow};

use crate::{PromptSink, SignInFailure, SignInProblem, SignInPrompt, credentials};
use librespot_core::authentication::Credentials;
use librespot_core::cache::Cache;
use librespot_core::{Session, SessionConfig};
use librespot_protocol::authentication::AuthenticationType;
use oauth2::{
    AuthUrl, AuthorizationCode, ClientId, CsrfToken, PkceCodeChallenge, RedirectUrl, Scope,
    TokenResponse as _, TokenUrl, basic::BasicClient,
};

pub const DEFAULT_CLIENT_ID: &str = "65b708073fc0480ea92a077233ca87bd";
pub const DEFAULT_REDIRECT_URI: &str = "http://127.0.0.1:8989/login";

const PRODUCT_WAIT: std::time::Duration = std::time::Duration::from_secs(5);
const PRODUCT_POLL: std::time::Duration = std::time::Duration::from_millis(100);

pub const SCOPES: &[&str] = &[
    "playlist-read-collaborative",
    "playlist-read-private",
    "streaming",
    "user-follow-read",
    "user-library-read",
    "user-read-email",
    "user-read-playback-state",
    "user-read-private",
    "user-read-recently-played",
    "user-top-read",
];

#[derive(Clone, Debug)]
pub struct AuthConfig {
    pub client_id: String,
    pub redirect_uri: String,
    pub cache_dir: PathBuf,
}

impl Default for AuthConfig {
    fn default() -> Self {
        Self {
            client_id: DEFAULT_CLIENT_ID.to_owned(),
            redirect_uri: DEFAULT_REDIRECT_URI.to_owned(),
            cache_dir: credentials::dir("spotify-account"),
        }
    }
}

impl AuthConfig {
    pub fn from_env() -> Self {
        let mut config = Self::default();
        if let Ok(redirect_uri) = std::env::var("HIKARI_SPOTIFY_REDIRECT_URI") {
            config.redirect_uri = redirect_uri;
        }
        config
    }

    /// The stored credential librespot writes after a successful connect.
    pub fn file(&self) -> PathBuf {
        self.cache_dir.join("credentials.json")
    }
}

pub fn release(config: &AuthConfig) {
    let Some(address) = socket_address(&config.redirect_uri) else {
        log::warn!(
            "auth: cannot read a socket address from {}",
            config.redirect_uri
        );
        return;
    };
    let Ok(mut stream) = std::net::TcpStream::connect(address) else {
        return;
    };
    let _ = std::io::Write::write_all(
        &mut stream,
        b"GET /cancel HTTP/1.1\r\nHost: localhost\r\n\r\n",
    );
}

fn socket_address(uri: &str) -> Option<String> {
    let url = oauth2::url::Url::parse(uri).ok()?;
    if url.scheme() != "http" || url.host_str() != Some("127.0.0.1") {
        return None;
    }
    Some(format!("127.0.0.1:{}", url.port_or_known_default()?))
}

pub async fn restore(config: &AuthConfig) -> Result<Option<Session>> {
    let session = session(config)?;
    let Some(credentials) = session.cache().and_then(|cache| cache.credentials()) else {
        return Ok(None);
    };

    session.connect(credentials, false).await.map_err(denied)?;
    premium(&session).await?;
    Ok(Some(session))
}

/// Authorizes a Spotify session. Import sessions request read-only scopes.
pub(super) async fn login(
    config: &AuthConfig,
    prompt: PromptSink,
    playback: bool,
) -> Result<Session> {
    let client_id = config.client_id.clone();
    let redirect_uri = config.redirect_uri.clone();

    let access_token =
        tokio::task::spawn_blocking(move || authorize(&client_id, &redirect_uri, prompt, playback))
            .await??;

    let session = session(config)?;
    session
        .connect(Credentials::with_access_token(access_token), false)
        .await
        .map_err(denied)?;
    if playback {
        premium(&session).await?;
    }
    Ok(session)
}

/// Saves the reusable credentials after both the account and its profile have been validated.
pub(super) fn remember(config: &AuthConfig, session: &Session) -> Result<()> {
    let auth_data = session.auth_data();
    anyhow::ensure!(
        !auth_data.is_empty(),
        "Spotify did not return reusable credentials"
    );
    let mut file = tempfile::NamedTempFile::new_in(&config.cache_dir)?;
    serde_json::to_writer(
        &mut file,
        &Credentials {
            username: Some(session.username()),
            auth_type: AuthenticationType::AUTHENTICATION_STORED_SPOTIFY_CREDENTIALS,
            auth_data,
        },
    )?;
    file.persist(config.file())
        .context("cannot save the Spotify credentials")?;
    Ok(())
}

fn authorize(
    client_id: &str,
    redirect_uri: &str,
    prompt: PromptSink,
    playback: bool,
) -> Result<String> {
    let client = BasicClient::new(ClientId::new(client_id.to_owned()))
        .set_auth_uri(AuthUrl::new(
            "https://accounts.spotify.com/authorize".to_owned(),
        )?)
        .set_token_uri(TokenUrl::new(
            "https://accounts.spotify.com/api/token".to_owned(),
        )?)
        .set_redirect_uri(RedirectUrl::new(redirect_uri.to_owned())?);
    let (challenge, verifier) = PkceCodeChallenge::new_random_sha256();
    let scopes = SCOPES
        .iter()
        .filter(|scope| {
            playback
                || matches!(
                    **scope,
                    "playlist-read-collaborative" | "playlist-read-private" | "user-library-read"
                )
        })
        .map(|scope| Scope::new((*scope).to_owned()));
    let (url, state) = client
        .authorize_url(CsrfToken::new_random)
        .add_scopes(scopes)
        .add_extra_param("show_dialog", "true")
        .set_pkce_challenge(challenge)
        .url();
    let address =
        socket_address(redirect_uri).context("Spotify redirect URI must use IPv4 loopback")?;
    let listener = TcpListener::bind(&address)
        .with_context(|| format!("cannot listen for Spotify login at {address}"))?;
    listener.set_nonblocking(true)?;
    let path = oauth2::url::Url::parse(redirect_uri)?.path().to_owned();
    prompt(SignInPrompt::Url(url.to_string()));
    open::that_in_background(url.as_str());

    let deadline = Instant::now() + Duration::from_secs(180);
    let code = loop {
        let mut stream = match listener.accept() {
            Ok((stream, _)) => stream,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                if Instant::now() >= deadline {
                    return Err(SignInFailure(SignInProblem::Cancelled).into());
                }
                std::thread::sleep(Duration::from_millis(40));
                continue;
            }
            Err(error) => return Err(error.into()),
        };
        stream.set_nonblocking(false)?;
        stream.set_read_timeout(Some(Duration::from_secs(2)))?;
        stream.set_write_timeout(Some(Duration::from_secs(2)))?;
        let mut request = String::new();
        if BufReader::new(&stream)
            .take(8192)
            .read_line(&mut request)
            .is_err()
        {
            continue;
        }
        let Some(target) = request
            .strip_prefix("GET ")
            .and_then(|request| request.split_once(' '))
            .map(|(target, _)| target)
        else {
            continue;
        };
        if target == "/cancel" {
            return Err(SignInFailure(SignInProblem::Cancelled).into());
        }
        let Ok(callback) = oauth2::url::Url::parse(&format!("http://127.0.0.1{target}")) else {
            continue;
        };
        if callback.path() != path {
            continue;
        }
        let query: std::collections::HashMap<_, _> = callback.query_pairs().collect();
        if query
            .get("state")
            .is_none_or(|value| value.as_ref() != state.secret())
        {
            continue;
        }

        let response = "You can return to Hikari Music.";
        let _ = write!(
            stream,
            "HTTP/1.1 200 OK\r\ncontent-type: text/plain\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{response}",
            response.len()
        );
        if let Some(error) = query.get("error") {
            let problem = match error.as_ref() {
                "access_denied" => SignInProblem::Cancelled,
                _ => SignInProblem::Refused,
            };
            return Err(SignInFailure(problem).into());
        }
        break query
            .get("code")
            .context("Spotify login callback had no authorization code")?
            .to_string();
    };
    let response = client
        .exchange_code(AuthorizationCode::new(code))
        .set_pkce_verifier(verifier)
        .request(&exchange)
        .map_err(|_| anyhow!("Spotify rejected the authorization code exchange"))?;
    Ok(response.access_token().secret().to_owned())
}

/// Carries one oauth2 request over reqwest. oauth2 only knows the reqwest it was built against,
/// so the workspace one is handed in as a plain function instead.
fn exchange(request: oauth2::HttpRequest) -> Result<oauth2::HttpResponse, reqwest::Error> {
    let sent = reqwest::blocking::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(12))
        .build()?
        .execute(request.try_into()?)?;
    let status = sent.status();
    let headers = sent.headers().clone();
    let mut response = http::Response::new(sent.bytes()?.to_vec());
    *response.status_mut() = status;
    *response.headers_mut() = headers;
    Ok(response)
}

async fn premium(session: &Session) -> Result<()> {
    let deadline = tokio::time::Instant::now() + PRODUCT_WAIT;
    loop {
        if let Some(account) = session.user_data().attributes.get("type") {
            match account.as_str() {
                "premium" => return Ok(()),
                _ => {
                    session.shutdown();
                    return Err(anyhow::Error::new(SignInFailure(SignInProblem::Premium)));
                }
            }
        }
        if tokio::time::Instant::now() >= deadline {
            session.shutdown();
            return Err(anyhow!("Spotify did not confirm the account type"));
        }
        tokio::time::sleep(PRODUCT_POLL).await;
    }
}

fn denied(error: librespot_core::Error) -> anyhow::Error {
    let problem = classify(&error.to_string());
    anyhow::Error::new(error).context(SignInFailure(problem))
}

fn classify(message: &str) -> SignInProblem {
    let message = message.to_lowercase();
    if message.contains("travel restriction") {
        return SignInProblem::Region;
    }
    if message.contains("bad credentials") || message.contains("invalid credentials") {
        return SignInProblem::Credentials;
    }
    if message.contains("connection")
        || message.contains("timed out")
        || message.contains("dns")
        || message.contains("network")
    {
        return SignInProblem::Network;
    }
    SignInProblem::Refused
}

pub fn forget(config: &AuthConfig) {
    credentials::remove(&config.file());
}

fn session(config: &AuthConfig) -> Result<Session> {
    let mut directory = std::fs::DirBuilder::new();
    directory.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut directory, 0o700);
    directory.create(&config.cache_dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&config.cache_dir, std::fs::Permissions::from_mode(0o700))?;
    }
    let cache = Cache::new(Some(config.cache_dir.as_path()), None, None, None)
        .with_context(|| format!("cannot open cache at {}", config.cache_dir.display()))?;

    let session_config = SessionConfig {
        client_id: config.client_id.clone(),
        ..Default::default()
    };

    Ok(Session::new(session_config, Some(cache)))
}

#[cfg(test)]
mod tests {
    use super::socket_address;

    #[test]
    fn reads_host_and_port() {
        assert_eq!(
            socket_address("http://127.0.0.1:8989/login").as_deref(),
            Some("127.0.0.1:8989")
        );
    }

    #[test]
    fn defaults_a_missing_port() {
        assert_eq!(
            socket_address("http://127.0.0.1/login").as_deref(),
            Some("127.0.0.1:80")
        );
    }

    #[test]
    fn rejects_a_uri_without_a_scheme() {
        assert!(socket_address("127.0.0.1:8989/login").is_none());
    }
}
