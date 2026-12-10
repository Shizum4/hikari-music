//! `hikari-music --hub`: the headless sync hub (docs/SYNC.md). It serves the PC's profile
//! documents to phones over plain HTTP on port 8797 and hosts Listen Together rooms. The GUI
//! reads and writes the same files under the same lock, so both can run at once.

mod connect;
mod nearby;
mod net;
mod protocol;
mod store;
mod together;

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context as _, Result};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Request, State, WebSocketUpgrade},
    http::StatusCode,
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde_json::{Value, json};

use store::{ProfileStore, VaultStore};

const BODY_LIMIT: usize = 8 * 1024 * 1024;

#[derive(Clone)]
struct Hub {
    store: Arc<dyn ProfileStore>,
    schema: Arc<jsonschema::Validator>,
    rooms: together::Rooms,
    connect: connect::Profiles,
}

pub fn configure_nearby(addresses: Vec<String>) -> Result<()> {
    nearby::configure(addresses)
}

pub fn start_nearby(handle: &tokio::runtime::Handle) {
    handle.spawn(async {
        if let Err(error) = nearby::run().await {
            log::error!("Direct library sync: {error:#}");
        }
    });
}

#[cfg(target_os = "linux")]
pub fn run() -> Result<()> {
    let config = net::Config::from_env()?;
    let schema = Arc::new(protocol::validator()?);
    let dir = profile_vault::state_root()?.join("library");
    let hub = Hub {
        store: Arc::new(VaultStore {
            dir,
            schema: schema.clone(),
        }),
        schema,
        rooms: together::Rooms::default(),
        connect: connect::Profiles::default(),
    };
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?
        .block_on(serve(
            config,
            router(hub, music::spotify::AuthConfig::from_env().file()),
        ))
}

#[cfg(target_os = "linux")]
async fn serve(config: net::Config, app: Router) -> Result<()> {
    if config.addresses.is_empty() {
        log::warn!("hub: HIKARI_MUSIC_BIND is empty, no phone can connect");
    }
    for address in &config.addresses {
        let listener = tokio::net::TcpListener::bind(address)
            .await
            .with_context(|| format!("cannot listen on {address}"))?;
        log::info!("hub: listening on http://{address}");
        let listener = net::FilteredListener(listener, config.peer);
        let app = app.clone();
        tokio::spawn(async move {
            if let Err(error) = axum::serve(listener, app).await {
                log::error!("hub: listener stopped: {error}");
            }
        });
    }
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = term.recv() => {}
    }
    Ok(())
}

fn router(hub: Hub, spotify_credentials: PathBuf) -> Router {
    Router::new()
        .route("/api/profiles", get(profiles))
        .route("/api/profiles/{id}", get(profile))
        .route("/api/profiles/{id}/merge", post(merge))
        .route_layer(middleware::from_fn_with_state(
            spotify_credentials,
            pause_for_spotify,
        ))
        .route("/api/health", get(health))
        .route(
            "/api/together",
            get(|State(hub): State<Hub>, ws: WebSocketUpgrade| async move {
                together::upgrade(ws, hub.rooms)
            }),
        )
        .route(
            "/api/connect",
            get(|State(hub): State<Hub>, ws: WebSocketUpgrade| async move {
                connect::upgrade(ws, hub.connect)
            }),
        )
        .layer(DefaultBodyLimit::max(BODY_LIMIT))
        .with_state(hub)
}

fn error(status: StatusCode, reason: &str) -> Response {
    (status, Json(json!({ "error": reason }))).into_response()
}

fn failed(err: anyhow::Error) -> Response {
    log::error!("hub: {err:#}");
    error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "the PC could not read its library",
    )
}

/// The store does blocking file I/O under a file lock.
async fn blocking<T: Send + 'static>(
    job: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(job).await?
}

/// Pauses profile reads and merges while the desktop holds a Full Spotify account.
async fn pause_for_spotify(
    State(credentials): State<PathBuf>,
    request: Request,
    next: Next,
) -> Response {
    if credentials.is_file() {
        return error(
            StatusCode::CONFLICT,
            "Hikari library sync is paused while the PC uses the full Spotify account",
        );
    }
    next.run(request).await
}

async fn health() -> Json<Value> {
    Json(json!({ "ok": true, "app": "hikari-music", "v": 1, "version": env!("CARGO_PKG_VERSION") }))
}

async fn profiles(State(hub): State<Hub>) -> Response {
    match blocking(move || hub.store.profiles()).await {
        Ok(profiles) => Json(json!({ "profiles": profiles })).into_response(),
        Err(err) => failed(err),
    }
}

async fn profile(State(hub): State<Hub>, Path(id): Path<String>) -> Response {
    if !protocol::valid_id(&id) {
        return error(StatusCode::NOT_FOUND, "no such profile");
    }
    match blocking(move || hub.store.document(&id)).await {
        Ok(Some(doc)) => answer(doc),
        Ok(None) => error(StatusCode::NOT_FOUND, "no such profile"),
        Err(err) => failed(err),
    }
}

async fn merge(
    State(hub): State<Hub>,
    Path(id): Path<String>,
    body: axum::body::Bytes,
) -> Response {
    if state::vault::account_mode() == Some(music::youtube::account::AccountMode::Full) {
        return error(
            StatusCode::CONFLICT,
            "Hikari library sync is paused while the PC uses the full YouTube Music account",
        );
    }
    let Ok(doc) = serde_json::from_slice::<Value>(&body) else {
        return error(StatusCode::BAD_REQUEST, "the body is not JSON");
    };
    if !protocol::valid_doc(&hub.schema, &doc) {
        return error(StatusCode::BAD_REQUEST, "not a valid profile document");
    }
    if protocol::profile_id(&doc) != Some(id.as_str()) {
        return error(
            StatusCode::BAD_REQUEST,
            "the document is for another profile",
        );
    }
    match blocking(move || hub.store.update(&id, doc)).await {
        Ok(merged) => answer(merged),
        Err(err) => failed(err),
    }
}

fn answer(doc: Value) -> Response {
    Json(json!({ "rev": protocol::revision(&doc), "doc": doc })).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request as HttpRequest;
    use tower::ServiceExt as _;

    fn fixture(name: &str) -> Value {
        let path = format!(
            "{}/../../../protocol/fixtures/valid/{name}.json",
            env!("CARGO_MANIFEST_DIR")
        );
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    async fn call(
        app: &Router,
        method: &str,
        uri: &str,
        body: Option<&Value>,
    ) -> (StatusCode, Value) {
        let request = HttpRequest::builder()
            .method(method)
            .uri(uri)
            .header("content-type", "application/json");
        let body = body.map_or(Body::empty(), |body| {
            Body::from(serde_json::to_vec(body).unwrap())
        });
        let response = app
            .clone()
            .oneshot(request.body(body).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    #[tokio::test]
    async fn merge_creates_lists_and_serves_a_profile() {
        let dir = tempfile::tempdir().unwrap();
        let schema = Arc::new(protocol::validator().unwrap());
        let spotify = dir.path().join("spotify-credentials.json");
        let app = router(
            Hub {
                store: Arc::new(VaultStore {
                    dir: dir.path().to_owned(),
                    schema: schema.clone(),
                }),
                schema,
                rooms: together::Rooms::default(),
                connect: connect::Profiles::default(),
            },
            spotify.clone(),
        );
        let doc = fixture("profile-doc.full");
        let id = doc["profile"]["id"].as_str().unwrap().to_owned();

        let (status, health) = call(&app, "GET", "/api/health", None).await;
        assert_eq!(
            (status, health["app"].as_str()),
            (StatusCode::OK, Some("hikari-music"))
        );
        assert_eq!(
            call(&app, "GET", &format!("/api/profiles/{id}"), None)
                .await
                .0,
            StatusCode::NOT_FOUND
        );

        std::fs::write(&spotify, "{}").unwrap();
        for (method, path) in [
            ("GET", "/api/profiles".to_owned()),
            ("GET", format!("/api/profiles/{id}")),
            ("POST", format!("/api/profiles/{id}/merge")),
        ] {
            let (status, body) = call(&app, method, &path, Some(&doc)).await;
            assert_eq!(status, StatusCode::CONFLICT);
            assert!(body["error"].as_str().unwrap().contains("full Spotify account"));
        }
        assert_eq!(call(&app, "GET", "/api/health", None).await.0, StatusCode::OK);
        std::fs::remove_file(&spotify).unwrap();

        let (status, merged) = call(
            &app,
            "POST",
            &format!("/api/profiles/{id}/merge"),
            Some(&doc),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(merged["doc"], protocol::merge(&doc, &doc));

        let (_, list) = call(&app, "GET", "/api/profiles", None).await;
        assert_eq!(list["profiles"][0]["id"], id.as_str());
        assert_eq!(list["profiles"][0]["rev"], merged["rev"]);

        let (status, got) = call(&app, "GET", &format!("/api/profiles/{id}"), None).await;
        assert_eq!((status, &got["rev"]), (StatusCode::OK, &merged["rev"]));

        let other = "00000000-0000-4000-8000-000000000000";
        assert_eq!(
            call(
                &app,
                "POST",
                &format!("/api/profiles/{other}/merge"),
                Some(&doc)
            )
            .await
            .0,
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            call(
                &app,
                "POST",
                &format!("/api/profiles/{id}/merge"),
                Some(&json!({"v": 1}))
            )
            .await
            .0,
            StatusCode::BAD_REQUEST
        );
    }

    #[test]
    fn documents_the_window_writes_pass_the_hub_schema() {
        use state::vault::doc::{DocRef, DocTrack};
        use state::vault::store::{Store, app_track};
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::load(dir.path().join("library"), dir.path().join("music"));
        let song = app_track(&DocTrack {
            source: "yt".into(),
            id: "dQw4w9WgXcQ".into(),
            title: "Song".into(),
            artist: "Artist".into(),
            album: Some("Album".into()),
            duration: 213,
            cover: None,
        });
        store.like_track("local", &song);
        let list = store.create_playlist("local", "Mix", None);
        store.add_to_playlist("local", &list, &[song.clone()]);
        store.like_collection(
            "local",
            "album",
            DocRef {
                source: "yt".into(),
                id: "MPREb_abc".into(),
                title: "Album".into(),
                subtitle: None,
                cover: None,
            },
        );
        store.played("local", &song);
        store.set_keeps_on_unlike("local", true);
        store.unlike_track("local", "dQw4w9WgXcQ");
        let text = std::fs::read_to_string(dir.path().join("library/local.json")).unwrap();
        let doc: Value = serde_json::from_str(&text).unwrap();
        let schema = protocol::validator().unwrap();
        assert!(
            protocol::valid_doc(&schema, &doc),
            "{:#?}",
            schema
                .iter_errors(&doc)
                .map(|e| e.to_string())
                .collect::<Vec<_>>()
        );
    }

    /// Two sockets on the real router: one opens a room, the other joins by its code and hears
    /// the state the first sends, in the frames the window's Listen Together client sends.
    #[tokio::test]
    async fn a_second_member_joins_by_code_and_hears_the_state() {
        use futures::{SinkExt as _, StreamExt as _};
        use tokio_tungstenite::tungstenite::Message;

        let dir = tempfile::tempdir().unwrap();
        let schema = Arc::new(protocol::validator().unwrap());
        let spotify = dir.path().join("spotify-credentials.json");
        let app = router(
            Hub {
                store: Arc::new(VaultStore {
                    dir: dir.path().to_owned(),
                    schema: schema.clone(),
                }),
                schema,
                rooms: together::Rooms::default(),
                connect: connect::Profiles::default(),
            },
            spotify,
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}/api/together", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await });

        async fn next(
            socket: &mut (
                     impl futures::Stream<Item = tokio_tungstenite::tungstenite::Result<Message>> + Unpin
                 ),
        ) -> Value {
            loop {
                if let Message::Text(text) = socket.next().await.unwrap().unwrap() {
                    return serde_json::from_str(&text).unwrap();
                }
            }
        }

        let (mut host, _) = tokio_tungstenite::connect_async(url.as_str())
            .await
            .unwrap();
        host.send(Message::text(r#"{"type":"join","room":"","name":"Shizu"}"#))
            .await
            .unwrap();
        let welcome = next(&mut host).await;
        assert_eq!(welcome["type"], "welcome");
        let code = welcome["room"].as_str().unwrap().to_owned();

        let (mut guest, _) = tokio_tungstenite::connect_async(url.as_str())
            .await
            .unwrap();
        let join = json!({"type": "join", "room": code, "name": "Phone"});
        guest.send(Message::text(join.to_string())).await.unwrap();
        let welcome = next(&mut guest).await;
        assert_eq!(welcome["members"], json!(["Shizu", "Phone"]));
        assert_eq!(next(&mut host).await["members"], json!(["Shizu", "Phone"]));

        let track = state::vault::doc::DocTrack {
            source: "yt".into(),
            id: "dQw4w9WgXcQ".into(),
            title: "Song".into(),
            artist: "Artist".into(),
            album: None,
            duration: 213,
            cover: None,
        };
        let state = json!({"type": "state", "track": track, "position": 1500, "playing": true});
        host.send(Message::text(state.to_string())).await.unwrap();
        let heard = next(&mut guest).await;
        assert_eq!(
            (
                &heard["type"],
                &heard["position"],
                &heard["by"],
                &heard["track"]["id"]
            ),
            (
                &json!("state"),
                &json!(1500),
                &json!("Shizu"),
                &json!("dQw4w9WgXcQ")
            )
        );
        assert!(heard["at"].as_u64().unwrap() > 0);
    }
    /// Hikari Connect over real sockets: the phone plays, the PC asks for a transfer and gets
    /// the phone's song in a `play` frame.
    #[tokio::test]
    async fn connect_transfers_playback_over_the_router() {
        use futures::{SinkExt as _, StreamExt as _};
        use tokio_tungstenite::tungstenite::Message;

        let dir = tempfile::tempdir().unwrap();
        let schema = Arc::new(protocol::validator().unwrap());
        let spotify = dir.path().join("spotify-credentials.json");
        let app = router(
            Hub {
                store: Arc::new(VaultStore {
                    dir: dir.path().to_owned(),
                    schema: schema.clone(),
                }),
                schema,
                rooms: together::Rooms::default(),
                connect: connect::Profiles::default(),
            },
            spotify,
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}/api/connect", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await });
        let fixture = |name: &str| fixture(name).to_string();

        async fn next(
            socket: &mut (
                     impl futures::Stream<Item = tokio_tungstenite::tungstenite::Result<Message>> + Unpin
                 ),
            kind: &str,
        ) -> Value {
            loop {
                if let Message::Text(text) = socket.next().await.unwrap().unwrap() {
                    let frame: Value = serde_json::from_str(&text).unwrap();
                    if frame["type"] == kind {
                        return frame;
                    }
                }
            }
        }

        let (mut phone, _) = tokio_tungstenite::connect_async(url.as_str())
            .await
            .unwrap();
        phone
            .send(Message::text(fixture("connect.hello")))
            .await
            .unwrap();
        next(&mut phone, "welcome").await;
        phone
            .send(Message::text(fixture("connect.queue-client")))
            .await
            .unwrap();
        phone
            .send(Message::text(fixture("connect.state-client")))
            .await
            .unwrap();
        next(&mut phone, "devices").await;

        let (mut pc, _) = tokio_tungstenite::connect_async(url.as_str())
            .await
            .unwrap();
        let mut hello = fixture("connect.hello").parse::<Value>().unwrap();
        hello["device"]["id"] = json!("pc0123456789abcd");
        hello["device"]["kind"] = json!("pc");
        pc.send(Message::text(hello.to_string())).await.unwrap();
        let welcome = next(&mut pc, "welcome").await;
        assert_eq!(welcome["active"], "ph0123456789abcd");
        assert_eq!(welcome["queue"]["tracks"].as_array().unwrap().len(), 3);

        pc.send(Message::text(fixture("connect.transfer")))
            .await
            .unwrap();
        let play = next(&mut pc, "play").await;
        assert_eq!(play["state"]["track"]["id"], "dQw4w9WgXcQ");
        assert_eq!(play["from"], "pc0123456789abcd");
    }
}
