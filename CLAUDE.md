# jayfin-windows

App Jellyfin cho Windows 10/11 — bản desktop của app iOS **Jayfin** (`../jayfin`, SwiftUI + MPVKit).
Khi port một màn hình, đọc code Swift tương ứng ở `../jayfin/Jayfin/` để lấy đúng endpoint/tham số
(vd. `Core/API/JellyfinClient+Library.swift`, `Features/Home/HomeModel.swift`), đừng đoán API.

## Vì sao chọn stack này
- **Rust + eframe/egui 0.37** (cùng stack với `../vcine-windows`): 1 file exe native Win32, không cần runtime
  (.NET / WebView2 / Electron), chạy từ Windows 10 trở lên, x64.
- **libmpv** cho phát video — giống app iOS (MPVKit): direct-play mọi container/codec (MKV, HEVC, AV1, ASS…),
  giải mã phần cứng (`hwdec=auto-safe`), `vo=libmpv` render OpenGL vào cửa sổ app. Nạp động `libmpv-2.dll` bằng `libloading`,
  build không cần import lib.
- Không dùng .NET/WinUI và Electron theo yêu cầu.

## Stack
- eframe dùng renderer **glow** (OpenGL, `default-features = false`, không wgpu) để mpv vẽ video qua render API.
- egui 0.37: `App::ui(&mut self, ui, frame)`, `egui::Panel::top`, `CentralPanel::show(ui, ..)`, `Id::new` deprecated.
- `egui_extras` (svg, image, http, webp) tải poster/backdrop từ URL; URL ảnh mang `api_key` (không gắn header được).
- `ureq` 3 blocking, luôn gọi trong thread nền qua `task::Task` (mpsc + `request_repaint`).
- `keyring` (windows-native) lưu mật khẩu + access token vào Windows Credential Manager (service `Jayfin`,
  key `pw.<uuid>` / `token.<uuid>`), thay Keychain bên iOS.
- Danh sách máy chủ + DeviceId: `%APPDATA%\Jayfin\sources.json`.

## Cấu trúc
- `src/jellyfin.rs` — model (BaseItem, MediaSource…) + `Client` (auth, views, resume, items, item, seasons,
  episodes, next_up, playback_info, stream_url, delivery_url, report Playing/Progress/Stopped). Header
  `Authorization: MediaBrowser Client="Jayfin", Device, DeviceId, Version, Token`.
- `src/store.rs` — `Source` / `SourceStore` / `sign_in()` (tự dùng user public không mật khẩu khi để trống username).
- `src/mpv.rs` — binding libmpv tối thiểu (create/option/command/property/wait_event) + `RenderContext`
  (`mpv_render_context` OpenGL, `wglGetProcAddress`; tạo/vẽ/huỷ khi context GL current — trong `App::ui` hoặc paint callback).
- `src/player.rs` — phiên phát: PlaybackInfo → stream `Videos/{id}/stream.{ext}?Static=true` → mpv,
  gắn phụ đề/audio ngoài sau FILE_LOADED (bật phụ đề ngoài mặc định, không có thì cái đầu — như iOS), báo tiến độ
  mỗi 10s, Stopped khi đóng. `Player` phải drop trên thread UI (huỷ render context trước khi tắt mpv).
- `src/link.rs` — link phát ngoài theo `../vcine/src/lib/iina.ts`: `iina://open?url=<EDL>&mpv_*=…` (cũng nhận `jayfin://open?…`,
  URL http(s) trần, Ctrl+V) → `player::start_link`, vào thẳng player, không cần máy chủ, không báo tiến độ. Chỉ nhận URL http(s) và
  option mpv trong `ALLOWED` (trang web nào cũng gọi được link). App đang chạy thì nhận link qua TCP 127.0.0.1:47812. Bản release
  tự đăng ký scheme trong HKCU khi mở; bản debug thì không (truyền link làm tham số dòng lệnh để thử).
- `src/settings.rs` — kiểu phụ đề (`%APPDATA%Jayfinsubtitle-style.json`) → option `sub-*` của mpv.
- `src/ui/` — `home` (hero + Xem tiếp + hàng theo thư viện), `library` (lưới phân trang + sắp xếp, dùng cả
  cho tìm kiếm), `detail` (phim / series với mùa + tập), `sources` (danh sách + form máy chủ), `widgets`.
- `src/image_loader.rs` — loader ảnh HTTP (thêm sau egui_extras → được thử trước): giải mã ở thread nền và thu nhỏ theo
  `maxWidth`/`maxHeight` trong URL, tối đa 4096 px. Cần vì proxy máy chủ có thể bỏ qua `maxWidth` (ảnh gốc TMDB 10000 px
  vượt giới hạn texture 8192 → panic).
- `src/updater.rs` — tự cập nhật từ GitHub Releases (repo public `bar9ain/jayfin-windows`): so `tag_name` với
  `CARGO_PKG_VERSION`, tải asset `jayfin-windows.exe` → `<exe>.new`, đổi exe đang chạy thành `.old`, thay, chạy lại.
  Tự kiểm tra khi mở bản release; menu máy chủ có "Kiểm tra cập nhật". `JAYFIN_UPDATE_URL` = JSON release giả để thử.
- `src/main.rs` — `JayfinApp`: thanh trên (logo, thư viện, tìm kiếm, menu máy chủ), stack điều hướng
  (Alt+← / nút chuột Back để quay lại), nhận sự kiện player.
- `assets/` — logo từ `../jayfin/Design/logo/kit` (lockup nền tối, icon 192px). `jayfin.ico` (16–256 px, bo góc, tạo từ
  `AppIcon-1024.png`) được `build.rs` (crate `winresource`, cần Windows SDK `rc.exe`) nhúng vào exe; trình cài cũng dùng.

## Quy ước UI
- Text giao diện tiếng Việt. Accent Jayfin Red `#FF3B30`, nền `BG` gần đen; mọi màu là hằng số ở `theme.rs`
  (theo `Design/logo/kit/GUIDELINES.md`). Font Segoe UI / Segoe UI Symbol (bold = Semibold).
- **Luôn dark**: `theme::install` gọi `set_theme(Dark)` + `set_visuals_of(Theme::Dark, ..)` — chỉ `set_visuals`
  là không đủ khi Windows ở light mode (widget sẽ trắng). `image_loading_spinners = false`.
- Thanh trên là `egui::Area` lớp phủ (gradient trong suốt), vẽ **sau** CentralPanel; hero / ảnh nền trang chi tiết
  tràn lên tận mép trên. Trang không có hero (Thư viện, Máy chủ) tự chừa `TOP_BAR_H`. Thanh trên chỉ có
  nút back, logo, ô tìm kiếm, menu máy chủ — **không** có tab thư viện (người dùng đã bỏ; vào thư viện qua
  "Xem tất cả" / tiêu đề hàng ở Home).
- Ảnh luôn giữ tỉ lệ: `widgets::paint_image(.., Fit::Cover)` (cắt giữa bằng UV) cho poster, card, backdrop.
  Không dùng `maintain_aspect_ratio(false)` trực tiếp (kéo méo).
- Vẽ nội dung đè lên ảnh bằng `widgets::overlay` (new_child), không dùng `scope_builder` — nó chiếm chỗ
  trong layout cha và kéo phần bên dưới dính lên hero.
- Nút, card, pill, tab vẽ tay bằng painter trong `ui/widgets.rs` (bo tròn, hover animate bằng `hover_t`),
  không dùng `egui::Button` mặc định cho UI chính. Icon (▶ ✓ kính lúp, chevron) vẽ bằng path, không dựa vào font.
- `egui::Margin` là **i8** (tối đa 127) — đừng dùng cho khoảng lề lớn; căn giữa bằng rect tự tính (xem `sources.rs`).
- Hàng cuộn ngang: `widgets::shelf_header` + `widgets::shelf` cùng `id` (nút ‹ › cuộn có animation).
  Home: thư viện `tvshows` dùng `wide_card` (16:9, như Xem tiếp), thư viện khác dùng `poster_card`.

## Chụp màn hình khi phát triển (`src/shot.rs`)
Không có công cụ chụp desktop → app tự chụp cửa sổ của nó (dùng dữ liệu máy chủ đang chọn):
```bash
JAYFIN_SCREENSHOT=out.png JAYFIN_SCREENSHOT_DELAY=12 JAYFIN_OPEN=series JAYFIN_WINDOW=1280x1400 ./target/debug/jayfin-windows.exe
```
`JAYFIN_OPEN` = `detail` | `series` | `library` | `search:<từ>` | `sources` | `add` | `play[:<tên>]` (phát mục đầu tiên / mục có tên chứa `<tên>`;
**báo tiến độ thật** lên máy chủ). `JAYFIN_MPV_LOG=<file>` ghi log mpv (log có api_key — để trong scratchpad, xoá sau). Kèm `JAYFIN_PLAYER_MENU=subs|audio|speed|source|style` (thêm `+` mở menu con) để chụp menu player. `JAYFIN_SCROLL=<px>` cuộn Home xuống
(cửa sổ bị giới hạn theo chiều cao màn hình, ~1080). Ảnh ra để trong scratchpad, không commit.
Bản dev đã bật `opt-level = 3` cho dependency (giải mã JPEG/WebP ở debug rất chậm).

## Player — hiện trạng & hướng tiếp
- Video vẽ trong cửa sổ app (`Player::video_shape` = paint callback egui_glow phủ toàn cửa sổ, mpv tự letterbox), control
  `ui/player.rs` vẽ đè (port `PlayerView.swift`, issue #1): thanh trên + menu tự vẽ Phụ đề (+ bảng Kiểu phụ đề), Âm thanh
  (+ Tăng âm 100–300%), Nguồn (khi >1 MediaSource), Tốc độ (+ Tốc độ khung hình = speed fps/fps gốc); tua 10s, tập
  trước/sau; thanh tua; thẻ 4K/HDR/codec/fps + độ tuổi. Phím: Space/K, ←/→, ↑/↓ âm lượng, M, F/F11, Esc, Alt+←.
- Chưa có: auto-play tập kế (Up next), nhớ audio theo series, cử chỉ.
- Chưa port: Settings đầy đủ, SearchHistory, Genres/Studios tabs của Library, xoá khỏi Xem tiếp.

## Lệnh
```powershell
powershell -ExecutionPolicy Bypass -File scripts\fetch-libmpv.ps1   # một lần: tải libmpv-2.dll vào libmpv\
cargo run
cargo build --release   # build: dist\ = target\release\jayfin-windows.exe + libmpv-2.dll
```
Phát hành: tăng `version` trong `Cargo.toml`, commit, rồi `powershell -ExecutionPolicy Bypass -File scripts\release.ps1 -Notes "…"`
(push, build, tạo release `v<version>` với `jayfin-windows-vX-setup.exe` (trình cài), `jayfin-windows.exe` cho
auto-update, zip exe+dll). Trình cài: Inno Setup 6 (`winget install JRSoftware.InnoSetup`), script `installer\jayfin.iss`
+ `installer\Vietnamese.isl` (Inno không có sẵn tiếng Việt; file .iss/.isl phải UTF-8 **có BOM**). Cài cho từng
người dùng vào `%LOCALAPPDATA%\Programs\Jayfin` (không cần admin) để updater trong app vẫn ghi đè exe được.
Commit không ghi Claude (không có dòng Co-Authored-By); author `bar9ain`.
`libmpv\` và `*.dll` đã gitignore.
