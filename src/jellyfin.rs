//! Client REST Jellyfin (blocking, gọi trong thread nền) — port từ
//! `Jayfin/Core/API/JellyfinClient*.swift` và `JellyfinModels.swift` của app iOS.

#![allow(non_snake_case)]

use std::collections::BTreeMap;
use std::sync::OnceLock;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const CLIENT_NAME: &str = "Jayfin";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

// ---------------------------------------------------------------- Models

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct PublicSystemInfo {
    pub ServerName: Option<String>,
    pub Version: Option<String>,
    pub Id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AuthUser {
    pub Id: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AuthenticationResult {
    pub User: AuthUser,
    pub AccessToken: String,
    pub ServerId: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PublicUser {
    pub Name: String,
    pub HasPassword: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ItemsResponse<T> {
    #[serde(default = "Vec::new")]
    pub Items: Vec<T>,
    pub TotalRecordCount: Option<i64>,
}

#[derive(Debug, Clone, Deserialize, Default, PartialEq)]
#[serde(default)]
pub struct UserData {
    pub PlaybackPositionTicks: Option<i64>,
    pub PlayedPercentage: Option<f64>,
    pub Played: Option<bool>,
    pub IsFavorite: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, Default, PartialEq)]
#[serde(default)]
pub struct NameIdPair {
    pub Name: String,
    pub Id: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default, PartialEq)]
#[serde(default)]
pub struct MediaStream {
    pub Type: Option<String>,
    pub Index: Option<i64>,
    pub Codec: Option<String>,
    pub Language: Option<String>,
    pub DisplayTitle: Option<String>,
    pub Title: Option<String>,
    pub IsExternal: Option<bool>,
    pub IsDefault: Option<bool>,
    pub DeliveryUrl: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default, PartialEq)]
#[serde(default)]
pub struct MediaSourceInfo {
    pub Id: String,
    pub Name: Option<String>,
    pub Container: Option<String>,
    pub RunTimeTicks: Option<i64>,
    pub Size: Option<i64>,
    pub MediaStreams: Option<Vec<MediaStream>>,
}

/// Tập con của BaseItemDto mà app dùng.
#[derive(Debug, Clone, Deserialize, Default, PartialEq)]
#[serde(default)]
pub struct BaseItem {
    pub Id: String,
    pub Name: Option<String>,
    pub OriginalTitle: Option<String>,
    pub Type: Option<String>,
    pub CollectionType: Option<String>,
    pub Overview: Option<String>,
    pub ProductionYear: Option<i64>,
    pub PremiereDate: Option<String>,
    pub CommunityRating: Option<f64>,
    pub CriticRating: Option<f64>,
    pub OfficialRating: Option<String>,
    pub Genres: Option<Vec<String>>,
    pub Studios: Option<Vec<NameIdPair>>,
    pub RunTimeTicks: Option<i64>,
    pub IsFolder: Option<bool>,
    pub PlayAccess: Option<String>,
    pub ChildCount: Option<i64>,

    pub SeriesId: Option<String>,
    pub SeriesName: Option<String>,
    pub SeasonId: Option<String>,
    pub SeasonName: Option<String>,
    pub IndexNumber: Option<i64>,
    pub ParentIndexNumber: Option<i64>,

    pub ImageTags: Option<BTreeMap<String, String>>,
    pub BackdropImageTags: Option<Vec<String>>,
    pub ParentBackdropItemId: Option<String>,
    pub ParentBackdropImageTags: Option<Vec<String>>,
    pub ParentLogoItemId: Option<String>,
    pub ParentLogoImageTag: Option<String>,
    pub ParentThumbItemId: Option<String>,
    pub ParentThumbImageTag: Option<String>,
    pub SeriesPrimaryImageTag: Option<String>,
    pub PrimaryImageAspectRatio: Option<f64>,

    pub MediaSources: Option<Vec<MediaSourceInfo>>,
    pub UserData: Option<UserData>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PlaybackInfoResponse {
    #[serde(default)]
    pub MediaSources: Vec<MediaSourceInfo>,
    pub PlaySessionId: Option<String>,
}

/// Body cho /Sessions/Playing, /Progress, /Stopped.
#[derive(Debug, Clone, Serialize)]
pub struct PlaybackReport {
    pub ItemId: String,
    pub MediaSourceId: String,
    pub PlaySessionId: Option<String>,
    pub PositionTicks: i64,
    pub RunTimeTicks: Option<i64>,
    pub IsPaused: bool,
    pub CanSeek: bool,
    pub PlayMethod: &'static str,
}

// ---------------------------------------------------------------- Display helpers

impl BaseItem {
    pub fn is_episode(&self) -> bool {
        self.Type.as_deref() == Some("Episode")
    }
    pub fn is_series(&self) -> bool {
        self.Type.as_deref() == Some("Series")
    }
    pub fn can_play(&self) -> bool {
        self.PlayAccess.as_deref() != Some("None")
    }
    /// Thư mục / thư viện / bộ sưu tập — mở trình duyệt thay vì trang chi tiết.
    pub fn is_folder_like(&self) -> bool {
        matches!(
            self.Type.as_deref(),
            Some("Folder" | "CollectionFolder" | "BoxSet" | "UserView" | "Genre" | "Studio")
        )
    }
    pub fn name(&self) -> &str {
        self.Name.as_deref().unwrap_or("")
    }
    pub fn progress(&self) -> Option<f32> {
        let pct = self.UserData.as_ref()?.PlayedPercentage?;
        (pct > 0.0).then(|| (pct / 100.0).min(1.0) as f32)
    }
    pub fn episode_label(&self) -> Option<String> {
        if !self.is_episode() {
            return None;
        }
        match (self.ParentIndexNumber, self.IndexNumber) {
            (Some(s), Some(e)) => Some(format!("S{s} · E{e}")),
            (None, Some(e)) => Some(format!("E{e}")),
            _ => self.SeasonName.clone(),
        }
    }
    fn tag(&self, kind: &str) -> Option<&String> {
        self.ImageTags.as_ref()?.get(kind)
    }

    pub fn backdrop_url(&self, c: &Client, max_width: u32) -> Option<String> {
        if let Some(tag) = self.BackdropImageTags.as_ref().and_then(|t| t.first()) {
            return Some(c.image_url(&self.Id, "Backdrop", Some(tag), Some(max_width)));
        }
        if let (Some(id), Some(tag)) = (
            &self.ParentBackdropItemId,
            self.ParentBackdropImageTags
                .as_ref()
                .and_then(|t| t.first()),
        ) {
            return Some(c.image_url(id, "Backdrop", Some(tag), Some(max_width)));
        }
        if let Some(tag) = self.tag("Thumb") {
            return Some(c.image_url(&self.Id, "Thumb", Some(tag), Some(max_width)));
        }
        if let (Some(id), Some(tag)) = (&self.ParentThumbItemId, &self.ParentThumbImageTag) {
            return Some(c.image_url(id, "Thumb", Some(tag), Some(max_width)));
        }
        self.tag("Primary")
            .map(|t| c.image_url(&self.Id, "Primary", Some(t), Some(max_width)))
    }

    pub fn poster_url(&self, c: &Client, max_width: u32) -> Option<String> {
        if self.is_episode() {
            if let (Some(id), Some(tag)) = (&self.SeriesId, &self.SeriesPrimaryImageTag) {
                return Some(c.image_url(id, "Primary", Some(tag), Some(max_width)));
            }
        }
        self.tag("Primary")
            .map(|t| c.image_url(&self.Id, "Primary", Some(t), Some(max_width)))
    }

    pub fn logo_url(&self, c: &Client, max_width: u32) -> Option<String> {
        if let Some(tag) = self.tag("Logo") {
            return Some(c.image_url(&self.Id, "Logo", Some(tag), Some(max_width)));
        }
        match (&self.ParentLogoItemId, &self.ParentLogoImageTag) {
            (Some(id), Some(tag)) => Some(c.image_url(id, "Logo", Some(tag), Some(max_width))),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------- Client

pub const CARD_FIELDS: &str = "Overview,Genres,CommunityRating,CriticRating,OfficialRating,ProductionYear,PrimaryImageAspectRatio,ChildCount,PremiereDate,RunTimeTicks";
pub const IMAGE_TYPES: &str = "Primary,Backdrop,Thumb,Logo";
const DETAIL_FIELDS: &str = "Overview,Genres,CommunityRating,CriticRating,OfficialRating,ProductionYear,PrimaryImageAspectRatio,ChildCount,PremiereDate,RunTimeTicks,MediaSources,MediaStreams,Studios,Taglines,Tags";
const EPISODE_FIELDS: &str = "Overview,PrimaryImageAspectRatio,MediaSources,MediaStreams,RunTimeTicks,CommunityRating,OfficialRating,PremiereDate";

type Query<'a> = Vec<(&'a str, Option<String>)>;

fn q<'a>(pairs: &[(&'a str, &str)]) -> Query<'a> {
    pairs
        .iter()
        .map(|(k, v)| (*k, Some(v.to_string())))
        .collect()
}

/// Client gắn với một base URL; rẻ để clone.
#[derive(Clone)]
pub struct Client {
    pub base_url: String,
    pub token: Option<String>,
    pub user_id: Option<String>,
}

fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(20)))
            .http_status_as_error(false)
            .build()
            .into()
    })
}

fn device_name() -> String {
    std::env::var("COMPUTERNAME")
        .unwrap_or_else(|_| "Windows PC".into())
        .replace('"', "")
}

impl Client {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            token: None,
            user_id: None,
        }
    }

    fn uid(&self) -> Option<String> {
        self.user_id.clone()
    }

    fn auth_header(&self) -> String {
        let mut v = format!(
            r#"MediaBrowser Client="{CLIENT_NAME}", Device="{}", DeviceId="{}", Version="{VERSION}""#,
            device_name(),
            crate::store::device_id()
        );
        if let Some(t) = &self.token {
            v.push_str(&format!(r#", Token="{t}""#));
        }
        v
    }

    /// URL có query đã encode, key sắp xếp ổn định (để cache ảnh trúng).
    pub fn url(&self, path: &str, query: &[(&str, Option<String>)]) -> String {
        let mut u = url::Url::parse(&format!(
            "{}/{}",
            self.base_url,
            path.trim_start_matches('/')
        ))
        .expect("base url hợp lệ");
        let mut items: Vec<_> = query
            .iter()
            .filter_map(|(k, v)| v.as_ref().map(|v| (*k, v)))
            .collect();
        items.sort_by(|a, b| a.0.cmp(b.0));
        if !items.is_empty() {
            let mut qp = u.query_pairs_mut();
            for (k, v) in items {
                qp.append_pair(k, v);
            }
        }
        u.to_string()
    }

    fn request(
        &self,
        method: &str,
        path: &str,
        query: &[(&str, Option<String>)],
        body: Option<Value>,
    ) -> Result<String, String> {
        let url = self.url(path, query);
        let auth = self.auth_header();
        let res = match (method, body) {
            ("POST", Some(b)) => agent()
                .post(&url)
                .header("Authorization", &auth)
                .header("Accept", "application/json")
                .send_json(b),
            ("POST", None) => agent()
                .post(&url)
                .header("Authorization", &auth)
                .header("Accept", "application/json")
                .send_empty(),
            _ => agent()
                .get(&url)
                .header("Authorization", &auth)
                .header("Accept", "application/json")
                .call(),
        };
        let mut res = res.map_err(|e| format!("Không kết nối được máy chủ: {e}"))?;
        let status = res.status().as_u16();
        if status == 401 {
            return Err("Sai tên đăng nhập hoặc mật khẩu".into());
        }
        if !(200..300).contains(&status) {
            return Err(format!("Máy chủ trả lỗi {status}"));
        }
        res.body_mut().read_to_string().map_err(|e| e.to_string())
    }

    fn get<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, Option<String>)],
    ) -> Result<T, String> {
        let text = self.request("GET", path, query, None)?;
        serde_json::from_str(&text).map_err(|e| format!("Dữ liệu không hợp lệ ({path}): {e}"))
    }

    // ---- Auth

    pub fn public_info(&self) -> Result<PublicSystemInfo, String> {
        self.get("System/Info/Public", &[])
    }

    pub fn public_users(&self) -> Result<Vec<PublicUser>, String> {
        self.get("Users/Public", &[])
    }

    pub fn authenticate(
        &self,
        username: &str,
        password: &str,
    ) -> Result<AuthenticationResult, String> {
        let body = serde_json::json!({ "Username": username, "Pw": password });
        let text = self.request("POST", "Users/AuthenticateByName", &[], Some(body))?;
        serde_json::from_str(&text).map_err(|e| e.to_string())
    }

    // ---- Library

    /// Ảnh mang token dạng `api_key` vì image loader không gắn được header.
    pub fn image_url(
        &self,
        item_id: &str,
        kind: &str,
        tag: Option<&String>,
        max_width: Option<u32>,
    ) -> String {
        self.url(
            &format!("Items/{item_id}/Images/{kind}"),
            &[
                ("tag", tag.cloned()),
                ("maxWidth", max_width.map(|w| w.to_string())),
                ("quality", Some("90".into())),
                ("api_key", self.token.clone()),
            ],
        )
    }

    pub fn views(&self) -> Result<Vec<BaseItem>, String> {
        Ok(self
            .get::<ItemsResponse<BaseItem>>("UserViews", &[("userId", self.uid())])?
            .Items)
    }

    pub fn resume(&self, limit: u32) -> Result<Vec<BaseItem>, String> {
        let mut query = q(&[
            ("StartIndex", "0"),
            ("MediaTypes", "Video"),
            ("Recursive", "true"),
            ("SortBy", "DatePlayed"),
            ("SortOrder", "Descending"),
            ("Fields", CARD_FIELDS),
            ("EnableImageTypes", IMAGE_TYPES),
        ]);
        query.push(("userId", self.uid()));
        query.push(("Limit", Some(limit.to_string())));
        Ok(self
            .get::<ItemsResponse<BaseItem>>("UserItems/Resume", &query)?
            .Items)
    }

    pub fn items(&self, iq: &ItemQuery) -> Result<ItemsResponse<BaseItem>, String> {
        let query: Query = vec![
            ("userId", self.uid()),
            ("ParentId", iq.parent_id.clone()),
            ("IncludeItemTypes", iq.include_item_types.clone()),
            ("Recursive", Some(iq.recursive.to_string())),
            ("SortBy", Some(iq.sort_by.clone())),
            ("SortOrder", Some(iq.sort_order.clone())),
            ("StartIndex", Some(iq.start_index.to_string())),
            ("Limit", Some(iq.limit.to_string())),
            ("SearchTerm", iq.search_term.clone()),
            ("Fields", Some(CARD_FIELDS.into())),
            ("EnableImageTypes", Some(IMAGE_TYPES.into())),
            ("EnableTotalRecordCount", Some("true".into())),
        ];
        self.get("Items", &query)
    }

    pub fn item(&self, id: &str) -> Result<BaseItem, String> {
        self.get(
            &format!("Users/{}/Items/{id}", self.user_id.as_deref().unwrap_or("")),
            &[("Fields", Some(DETAIL_FIELDS.into()))],
        )
    }

    pub fn seasons(&self, series_id: &str) -> Result<Vec<BaseItem>, String> {
        let query = vec![
            ("UserId", self.uid()),
            ("Fields", Some("PrimaryImageAspectRatio,ChildCount".into())),
        ];
        Ok(self
            .get::<ItemsResponse<BaseItem>>(&format!("Shows/{series_id}/Seasons"), &query)?
            .Items)
    }

    pub fn episodes(&self, series_id: &str, season_id: &str) -> Result<Vec<BaseItem>, String> {
        let query = vec![
            ("UserId", self.uid()),
            ("SeasonId", Some(season_id.into())),
            ("Fields", Some(EPISODE_FIELDS.into())),
            ("EnableImageTypes", Some("Primary,Backdrop,Thumb".into())),
        ];
        Ok(self
            .get::<ItemsResponse<BaseItem>>(&format!("Shows/{series_id}/Episodes"), &query)?
            .Items)
    }

    pub fn next_up(&self, series_id: &str) -> Result<Option<BaseItem>, String> {
        let query = vec![
            ("UserId", self.uid()),
            ("SeriesId", Some(series_id.into())),
            ("Limit", Some("1".into())),
            ("Fields", Some(EPISODE_FIELDS.into())),
        ];
        Ok(self
            .get::<ItemsResponse<BaseItem>>("Shows/NextUp", &query)?
            .Items
            .into_iter()
            .next())
    }

    // ---- Playback

    pub fn playback_info(&self, item_id: &str) -> Result<PlaybackInfoResponse, String> {
        let query = vec![
            ("UserId", self.uid()),
            ("IsPlayback", Some("true".into())),
            ("AutoOpenLiveStream", Some("true".into())),
        ];
        let body = serde_json::json!({ "UserId": self.user_id });
        let text = self.request(
            "POST",
            &format!("Items/{item_id}/PlaybackInfo"),
            &query,
            Some(body),
        )?;
        serde_json::from_str(&text).map_err(|e| e.to_string())
    }

    /// Stream direct-play (Static=true), cùng dạng app iOS dùng.
    pub fn stream_url(
        &self,
        item_id: &str,
        source: &MediaSourceInfo,
        play_session_id: Option<&str>,
    ) -> String {
        let ext = source
            .Container
            .as_deref()
            .and_then(|c| c.split(',').next())
            .map(|c| format!(".{c}"))
            .unwrap_or_default();
        self.url(
            &format!("Videos/{item_id}/stream{ext}"),
            &[
                ("Static", Some("true".into())),
                ("MediaSourceId", Some(source.Id.clone())),
                ("PlaySessionId", play_session_id.map(String::from)),
                ("DeviceId", Some(crate::store::device_id())),
                ("api_key", self.token.clone()),
            ],
        )
    }

    /// Resolve `DeliveryUrl` tương đối (phụ đề/audio ngoài) và gắn token.
    pub fn delivery_url(&self, path: &str) -> String {
        if path.starts_with("http://") || path.starts_with("https://") {
            return path.to_string();
        }
        let (p, rest) = path.split_once('?').unwrap_or((path, ""));
        let mut query: Vec<(String, Option<String>)> = url::form_urlencoded::parse(rest.as_bytes())
            .map(|(k, v)| (k.into_owned(), Some(v.into_owned())))
            .collect();
        query.push(("api_key".into(), self.token.clone()));
        let borrowed: Vec<(&str, Option<String>)> =
            query.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
        self.url(p, &borrowed)
    }

    pub fn report(&self, kind: ReportKind, r: &PlaybackReport) {
        let path = match kind {
            ReportKind::Start => "Sessions/Playing",
            ReportKind::Progress => "Sessions/Playing/Progress",
            ReportKind::Stopped => "Sessions/Playing/Stopped",
        };
        let _ = self.request(
            "POST",
            path,
            &[],
            Some(serde_json::to_value(r).unwrap_or_default()),
        );
    }
}

#[derive(Clone, Copy)]
pub enum ReportKind {
    Start,
    Progress,
    Stopped,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ItemQuery {
    pub parent_id: Option<String>,
    pub include_item_types: Option<String>,
    pub recursive: bool,
    pub sort_by: String,
    pub sort_order: String,
    pub start_index: u32,
    pub limit: u32,
    pub search_term: Option<String>,
}

impl Default for ItemQuery {
    fn default() -> Self {
        Self {
            parent_id: None,
            include_item_types: Some("Movie,Series".into()),
            recursive: true,
            sort_by: "DateLastContentAdded,DateCreated,SortName".into(),
            sort_order: "Descending".into(),
            start_index: 0,
            limit: 20,
            search_term: None,
        }
    }
}
