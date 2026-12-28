//! Tests over real HTTP against a real server on an ephemeral loopback port.

mod access;
mod analytics;
mod answer;
mod around;
mod assistant;
mod briefs;
mod catalog;
mod channels;
mod client;
mod content;
mod contract;
mod data_center;
mod desk;
mod directory;
mod duty;
mod embed;
mod events;
mod factor;
mod fields;
mod hub;
mod layers;
mod live;
mod maintenance;
mod mapdata;
mod open_data;
mod openapi;
/// The hand-made road networks of the routing tests.
#[path = "../../../routing/tests/common/mod.rs"]
mod osm;
mod planets;
mod sources;
mod statistics;
mod storms;
mod terrain;
mod tracks;
mod updates;
mod voice;
mod world;

pub use client::{Client, Reply};

use crate::{Config, Handle, backup, start};
use serde_json::{Value, json};
use std::path::Path;
use std::time::Duration;

pub const PASSWORD: &str = "correct horse battery";

pub struct TestServer {
    pub dir: tempfile::TempDir,
    pub config: Config,
    pub handle: Handle,
}

pub fn config(dir: &Path) -> Config {
    let mut c = Config::new(dir.join("data"), dir.join("state"));
    c.listen = ([127, 0, 0, 1], 0).into();
    // No test may ask somebody else's server by accident.
    c.sources = false;
    c.limits.shutdown_timeout = Duration::from_secs(5);
    c
}

impl TestServer {
    pub async fn with(prepare: impl FnOnce(&Path, &mut Config)) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut config = config(dir.path());
        prepare(dir.path(), &mut config);
        let handle = start(config.clone()).await.unwrap();
        handle.reload().await;
        Self {
            dir,
            config,
            handle,
        }
    }

    pub async fn new() -> Self {
        Self::with(|_, _| {}).await
    }

    pub fn client(&self) -> Client {
        Client::new(self.handle.addr())
    }

    /// Creates an organization directly and signs its owner in.
    pub async fn org(&self, login: &str) -> Client {
        let (c, l) = (self.config.clone(), login.to_owned());
        tokio::task::spawn_blocking(move || {
            backup::create_org(&c, &format!("Org of {l}"), &l, "Owner", PASSWORD).unwrap()
        })
        .await
        .unwrap();
        self.sign_in(login).await
    }

    pub async fn sign_in(&self, login: &str) -> Client {
        let mut c = self.client();
        let r = c
            .post(
                "/api/v1/auth/login",
                json!({"login": login, "password": PASSWORD}),
            )
            .await;
        assert_eq!(r.status, 200, "{r:?}");
        c
    }

    /// Lets `owner` create a user with this role and signs the user in.
    pub async fn user(&self, owner: &mut Client, login: &str, role: &str) -> Client {
        let body = json!({"login": login, "name": login, "role": role, "password": PASSWORD});
        let r = owner.post("/api/v1/users", body).await;
        assert_eq!(r.status, 201, "{r:?}");
        self.sign_in(login).await
    }

    /// Lets `owner` create a key; returns a client using it.
    pub async fn key(&self, owner: &mut Client, extra: Value) -> Client {
        let mut body = json!({"name": "test key", "scopes": ["tiles"]});
        for (k, v) in extra.as_object().unwrap() {
            body[k] = v.clone();
        }
        let r = owner.post("/api/v1/keys", body).await;
        assert_eq!(r.status, 201, "{r:?}");
        self.client().bearer(r.json()["key"].as_str().unwrap())
    }
}

pub fn point_layer(name: &str) -> Value {
    json!({"type": "FeatureCollection", "name": name, "features": [
        {"type": "Feature", "properties": {"title": "Secret depot"},
         "geometry": {"type": "Point", "coordinates": [76.945465, 43.238949]}}
    ]})
}
