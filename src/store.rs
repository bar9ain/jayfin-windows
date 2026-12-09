//! Danh sách máy chủ (port `Source.swift` + `SourceStore.swift`).
//! Thông tin chung lưu ở `%APPDATA%\Jayfin\sources.json`; mật khẩu và access token
//! lưu trong Windows Credential Manager (thay cho Keychain trên iOS).

use std::path::PathBuf;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::jellyfin::Client;

const KEYRING_SERVICE: &str = "Jayfin";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Scheme {
    #[default]
    Https,
    Http,
}

impl Scheme {
    pub fn as_str(self) -> &'static str {
        match self {
            Scheme::Https => "https",
            Scheme::Http => "http",
        }
    }
    pub fn default_port(self) -> u16 {
        match self {
            Scheme::Https => 443,
            Scheme::Http => 8096,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Source {
    pub id: Uuid,
    pub name: String,
    #[serde(default)]
    pub scheme: Scheme,
    pub host: String,
    pub port: u16,
    /// Base path khi máy chủ nằm sau reverse proxy, vd. "/jellyfin".
    #[serde(default)]
    pub path: String,
    pub username: String,
    pub server_id: Option<String>,
    pub server_name: Option<String>,
    pub user_id: Option<String>,
}

impl Source {
    pub fn draft() -> Self {
        Self {
            id: Uuid::new_v4(),
            name: String::new(),
            scheme: Scheme::Https,
            host: String::new(),
            port: 443,
            path: String::new(),
            username: String::new(),
            server_id: None,
            server_name: None,
            user_id: None,
        }
    }

    pub fn base_url(&self) -> Option<String> {
        let host = self.host.trim();
        if host.is_empty() || host.contains(['/', ' ']) {
            return None;
        }
        let implicit = if self.scheme == Scheme::Https {
            443
        } else {
            80
        };
        let port = if self.port == implicit {
            String::new()
        } else {
            format!(":{}", self.port)
        };
        let path = self.path.trim().trim_matches('/');
        let path = if path.is_empty() {
            String::new()
        } else {
            format!("/{path}")
        };
        let url = format!("{}://{host}{port}{path}", self.scheme.as_str());
        url::Url::parse(&url).ok().map(|_| url)
    }

    pub fn display_address(&self) -> String {
        self.base_url().unwrap_or_else(|| self.host.clone())
    }

    pub fn password(&self) -> Option<String> {
        secret_get(&format!("pw.{}", self.id))
    }
    pub fn set_password(&self, v: Option<&str>) {
        secret_set(&format!("pw.{}", self.id), v)
    }
    pub fn access_token(&self) -> Option<String> {
        secret_get(&format!("token.{}", self.id))
    }
    pub fn set_access_token(&self, v: Option<&str>) {
        secret_set(&format!("token.{}", self.id), v)
    }

    pub fn client(&self) -> Option<Client> {
        let mut c = Client::new(self.base_url()?);
        c.token = self.access_token();
        c.user_id = self.user_id.clone();
        Some(c)
    }
}

fn secret_get(key: &str) -> Option<String> {
    keyring::Entry::new(KEYRING_SERVICE, key)
        .ok()?
        .get_password()
        .ok()
}

fn secret_set(key: &str, value: Option<&str>) {
    let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, key) else {
        return;
    };
    match value {
        Some(v) => {
            let _ = entry.set_password(v);
        }
        None => {
            let _ = entry.delete_credential();
        }
    }
}

// ---------------------------------------------------------------- Persistence

pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("Jayfin")
}

#[derive(Default, Serialize, Deserialize)]
struct Persisted {
    sources: Vec<Source>,
    current_id: Option<Uuid>,
    #[serde(default)]
    device_id: Option<String>,
}

fn read_persisted() -> Persisted {
    std::fs::read(data_dir().join("sources.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// DeviceId cố định cho máy này (Jellyfin dùng để phân biệt phiên).
pub fn device_id() -> String {
    static ID: OnceLock<String> = OnceLock::new();
    ID.get_or_init(|| {
        let mut p = read_persisted();
        if let Some(id) = p.device_id.clone() {
            return id;
        }
        let id = Uuid::new_v4().to_string();
        p.device_id = Some(id.clone());
        write_persisted(&p);
        id
    })
    .clone()
}

fn write_persisted(p: &Persisted) {
    let dir = data_dir();
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(json) = serde_json::to_vec_pretty(p) {
        let tmp = dir.join("sources.json.tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(tmp, dir.join("sources.json"));
        }
    }
}

pub struct SourceStore {
    pub sources: Vec<Source>,
    current_id: Option<Uuid>,
}

impl SourceStore {
    pub fn load() -> Self {
        let p = read_persisted();
        Self {
            sources: p.sources,
            current_id: p.current_id,
        }
    }

    pub fn current(&self) -> Option<&Source> {
        self.sources
            .iter()
            .find(|s| Some(s.id) == self.current_id)
            .or(self.sources.first())
    }

    pub fn set_current(&mut self, id: Uuid) {
        self.current_id = Some(id);
        self.persist();
    }

    /// Lưu (thêm mới hoặc thay thế cùng id) một source đã đăng nhập thành công.
    pub fn upsert(&mut self, source: Source) {
        if let Some(i) = self.sources.iter().position(|s| s.id == source.id) {
            self.sources[i] = source;
        } else {
            if self.current_id.is_none() {
                self.current_id = Some(source.id);
            }
            self.sources.push(source);
        }
        self.persist();
    }

    pub fn delete(&mut self, id: Uuid) {
        if let Some(s) = self.sources.iter().find(|s| s.id == id) {
            s.set_password(None);
            s.set_access_token(None);
        }
        self.sources.retain(|s| s.id != id);
        if self.current_id == Some(id) {
            self.current_id = self.sources.first().map(|s| s.id);
        }
        self.persist();
    }

    fn persist(&self) {
        let mut p = read_persisted();
        p.sources = self.sources.clone();
        p.current_id = self.current_id;
        write_persisted(&p);
    }
}

/// Kiểm tra máy chủ, đăng nhập và trả về source đã điền thông tin (chạy trong thread nền).
pub fn sign_in(draft: Source, password: String) -> Result<Source, String> {
    let base = draft.base_url().ok_or("Địa chỉ máy chủ không hợp lệ")?;
    let anon = Client::new(base);
    let info = anon.public_info()?;
    let mut username = draft.username.trim().to_string();
    if username.is_empty() {
        // Không nhập tài khoản: dùng user public không mật khẩu nếu máy chủ có.
        username = anon
            .public_users()?
            .into_iter()
            .find(|u| u.HasPassword != Some(true))
            .map(|u| u.Name)
            .ok_or("Máy chủ không có user công khai. Hãy nhập tên đăng nhập.")?;
    }
    let auth = anon.authenticate(&username, &password)?;

    let mut s = draft;
    s.server_id = info.Id.or(auth.ServerId);
    s.server_name = info.ServerName.clone();
    s.user_id = Some(auth.User.Id);
    if s.name.trim().is_empty() {
        s.name = info.ServerName.unwrap_or_else(|| s.host.clone());
    }
    s.set_password(Some(&password));
    s.set_access_token(Some(&auth.AccessToken));
    Ok(s)
}
