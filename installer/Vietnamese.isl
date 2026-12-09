; Bản dịch tiếng Việt cho các câu hiển thị trong trình cài Jayfin.
; Nạp sau compiler:Default.isl nên câu nào không có ở đây sẽ dùng tiếng Anh.

[LangOptions]
LanguageName=Tiếng Việt
LanguageID=$042A
LanguageCodePage=0

[Messages]
SetupAppTitle=Cài đặt
SetupWindowTitle=Cài đặt %1
UninstallAppTitle=Gỡ cài đặt
UninstallAppFullTitle=Gỡ cài đặt %1
SetupLdrStartupMessage=Chương trình sẽ cài %1. Tiếp tục?
SetupAlreadyRunning=Trình cài đặt đang chạy.
ExitSetupTitle=Thoát cài đặt
ExitSetupMessage=Chưa cài đặt xong. Nếu thoát bây giờ, chương trình sẽ không được cài.%n%nBạn có thể chạy lại trình cài đặt sau.%n%nThoát cài đặt?
AboutSetupMenuItem=&Giới thiệu…

ButtonBack=< &Quay lại
ButtonNext=&Tiếp >
ButtonInstall=&Cài đặt
ButtonOK=OK
ButtonCancel=Huỷ
ButtonYes=&Có
ButtonNo=&Không
ButtonFinish=&Xong
ButtonBrowse=&Chọn…
ButtonWizardBrowse=C&họn…

WelcomeLabel1=Chào mừng đến với trình cài đặt [name]
WelcomeLabel2=Trình cài đặt sẽ cài [name/ver] vào máy của bạn.%n%nNên đóng các ứng dụng khác trước khi tiếp tục.

WizardSelectDir=Chọn thư mục cài đặt
SelectDirDesc=Cài [name] vào đâu?
SelectDirLabel3=[name] sẽ được cài vào thư mục sau.
SelectDirBrowseLabel=Bấm Tiếp để tiếp tục. Muốn chọn thư mục khác thì bấm Chọn.
DiskSpaceGBLabel=Cần ít nhất [gb] GB dung lượng trống.
DiskSpaceMBLabel=Cần ít nhất [mb] MB dung lượng trống.
ButtonNewFolder=&Tạo thư mục mới
BrowseDialogTitle=Chọn thư mục
BrowseDialogLabel=Chọn một thư mục trong danh sách rồi bấm OK.
NewFolderName=Thư mục mới
InvalidPath=Cần nhập đường dẫn đầy đủ có ổ đĩa, ví dụ:%n%nC:\APP%n%nhoặc đường dẫn mạng dạng:%n%n\\server\share
InvalidDrive=Ổ đĩa hoặc thư mục mạng đã chọn không tồn tại hoặc không truy cập được. Hãy chọn chỗ khác.
DiskSpaceWarningTitle=Không đủ dung lượng
DiskSpaceWarning=Cần ít nhất %1 KB dung lượng trống nhưng ổ đã chọn chỉ còn %2 KB.%n%nVẫn tiếp tục?
DirExistsTitle=Thư mục đã có
DirExists=Thư mục:%n%n%1%n%nđã tồn tại. Vẫn cài vào thư mục này?
DirDoesntExistTitle=Thư mục chưa có
DirDoesntExist=Thư mục:%n%n%1%n%nchưa tồn tại. Tạo thư mục này?

WizardSelectTasks=Tuỳ chọn thêm
SelectTasksDesc=Bạn muốn làm thêm những gì?
SelectTasksLabel2=Chọn các việc trình cài đặt sẽ làm thêm khi cài [name], rồi bấm Tiếp.

WizardReady=Sẵn sàng cài đặt
ReadyLabel1=Trình cài đặt đã sẵn sàng cài [name] vào máy của bạn.
ReadyLabel2a=Bấm Cài đặt để tiếp tục, hoặc Quay lại nếu muốn xem lại tuỳ chọn.
ReadyLabel2b=Bấm Cài đặt để tiếp tục.

WizardPreparing=Chuẩn bị cài đặt
PreparingDesc=Trình cài đặt đang chuẩn bị cài [name] vào máy của bạn.
ApplicationsFound=Các ứng dụng sau đang dùng file cần cập nhật. Nên để trình cài đặt tự đóng chúng.
ApplicationsFound2=Các ứng dụng sau đang dùng file cần cập nhật. Nên để trình cài đặt tự đóng chúng; cài xong sẽ mở lại.
CloseApplications=&Tự đóng các ứng dụng
DontCloseApplications=&Không đóng

WizardInstalling=Đang cài đặt
InstallingLabel=Vui lòng chờ trong khi [name] được cài vào máy.

FinishedHeadingLabel=Đã cài xong [name]
FinishedLabelNoIcons=[name] đã được cài vào máy của bạn.
FinishedLabel=[name] đã được cài vào máy của bạn. Có thể mở app từ shortcut vừa tạo.
ClickFinish=Bấm Xong để đóng trình cài đặt.
RunEntryExec=Mở %1

StatusClosingApplications=Đang đóng ứng dụng…
StatusCreateDirs=Đang tạo thư mục…
StatusExtractFiles=Đang chép file…
StatusCreateIcons=Đang tạo shortcut…
StatusCreateRegistryEntries=Đang ghi registry…
StatusRegisterFiles=Đang đăng ký file…
StatusSavingUninstall=Đang lưu thông tin gỡ cài đặt…
StatusRunProgram=Đang hoàn tất…
StatusRestartingApplications=Đang mở lại ứng dụng…
StatusRollback=Đang hoàn tác…

ConfirmUninstall=Gỡ hoàn toàn %1 khỏi máy?
UninstallStatusLabel=Vui lòng chờ trong khi %1 được gỡ khỏi máy.
UninstalledAll=Đã gỡ %1 khỏi máy.
UninstalledMost=Đã gỡ %1.%n%nMột số mục không xoá được, bạn có thể tự xoá.
WizardUninstalling=Gỡ cài đặt
StatusUninstalling=Đang gỡ %1…

[CustomMessages]
AdditionalIcons=Shortcut:
CreateDesktopIcon=Tạo shortcut ngoài &Desktop
UninstallProgram=Gỡ %1
LaunchProgram=Mở %1
