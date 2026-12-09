pub mod detail;
pub mod home;
pub mod library;
pub mod player;
pub mod sources;
pub mod widgets;

use crate::jellyfin::{BaseItem, ItemQuery};

/// Điểm đến điều hướng (port `Route.swift`).
#[derive(Clone)]
pub enum Route {
    Item(BaseItem),
    Library { title: String, query: ItemQuery },
}

impl Route {
    /// Thư mục mở trình duyệt, còn lại mở chi tiết.
    pub fn for_item(item: &BaseItem) -> Route {
        if item.is_folder_like() {
            Route::library(item)
        } else {
            Route::Item(item.clone())
        }
    }

    pub fn library(folder: &BaseItem) -> Route {
        let movies_or_shows =
            matches!(folder.CollectionType.as_deref(), Some("movies" | "tvshows"));
        Route::Library {
            title: folder.name().to_string(),
            query: ItemQuery {
                parent_id: Some(folder.Id.clone()),
                // Thư viện phim/series: lấy đệ quy; thư mục khác: liệt kê nội dung trực tiếp.
                include_item_types: movies_or_shows.then(|| "Movie,Series".into()),
                recursive: movies_or_shows,
                sort_by: if movies_or_shows {
                    "SortName".into()
                } else {
                    "IsFolder,SortName".into()
                },
                sort_order: "Ascending".into(),
                limit: 60,
                ..Default::default()
            },
        }
    }
}

pub enum Action {
    None,
    Push(Route),
    Play {
        item: BaseItem,
        start_ticks: Option<i64>,
    },
}
