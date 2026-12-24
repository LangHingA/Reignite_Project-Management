// Rust 入口把 Slint 的按钮和状态连接到项目扫描逻辑。
mod core;

use rfd::FileDialog;
use slint::{ModelRc, VecModel};
use std::path::PathBuf;

// 引入 build.rs 从 ui/main.slint 生成的窗口和数据类型。
slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    let window = MainWindow::new()?;

    // 回调只保存窗口弱引用，避免窗口和回调互相持有而无法释放。
    let window_weak = window.as_weak();
    window.on_select_folder(move || {
        if let Some(folder) = FileDialog::new().set_title("选择扫描目录").pick_folder() {
            if let Some(window) = window_weak.upgrade() {
                window.set_target_folder(folder.to_string_lossy().as_ref().into());
                window.invoke_scan_folder();
            }
        }
    });

    let window_weak = window.as_weak();
    window.on_scan_folder(move || {
        let Some(window) = window_weak.upgrade() else {
            return;
        };

        if window.get_scanning() {
            return;
        }

        let folder_text = window.get_target_folder();
        let folder = folder_text.as_str();
        if folder.trim().is_empty() {
            window.set_status_text("请输入或选择扫描目录。".into());
            return;
        }

        window.set_scanning(true);
        window.set_status_text("正在扫描项目…".into());
        window.set_projects(ModelRc::default());

        let folder = PathBuf::from(folder);
        let window_weak = window.as_weak();

        // 文件扫描在后台执行。扫描完成后，把界面更新交回主线程。
        std::thread::spawn(move || {
            let result = core::scanner::scan_projects(&folder);
            let _ = window_weak.upgrade_in_event_loop(move |window| {
                window.set_scanning(false);
                match result {
                    Ok(report) => {
                        // 单独显示所选目录的判定，项目总数仍包含所有识别到的目录。
                        let root_status = match &report.root_kind {
                            Some(kind) => format!("所选文件夹是项目（{kind}）。"),
                            None => "所选文件夹未识别到项目标记。".into(),
                        };
                        let mut status =
                            format!("{root_status} 共找到 {} 个项目。", report.projects.len());
                        if let Some(error) = report.errors.first() {
                            use core::scanner::ScanErrorKind;
                            let reason = match error.kind {
                                ScanErrorKind::PermissionDenied => "权限不足",
                                ScanErrorKind::NotFound => "路径不存在",
                                ScanErrorKind::Other => "读取失败",
                            };
                            status.push_str(&format!(
                                "有 {} 个条目无法读取。首个错误：{}（{}：{}）",
                                report.errors.len(),
                                error.path.display(),
                                reason,
                                error.message
                            ));
                        }

                        // 把扫描层的项目转换为 Slint 列表使用的一行数据。
                        let rows: Vec<ProjectRow> = report
                            .projects
                            .into_iter()
                            .map(|project| ProjectRow {
                                // 列表标题显示目录名。扫描磁盘根目录时用完整路径兜底。
                                name: project
                                    .path
                                    .file_name()
                                    .unwrap_or(project.path.as_os_str())
                                    .to_string_lossy()
                                    .as_ref()
                                    .into(),
                                kind: project.kind.into(),
                                languages: if project.languages.is_empty() {
                                    "未识别到源文件语言".into()
                                } else {
                                    project
                                        .languages
                                        .into_iter()
                                        .collect::<Vec<_>>()
                                        .join("、")
                                        .into()
                                },
                                path: project.path.to_string_lossy().as_ref().into(),
                            })
                            .collect();
                        window.set_projects(ModelRc::new(VecModel::from(rows)));
                        window.set_status_text(status.into());
                    }
                    Err(error) => {
                        window.set_status_text(format!("无法扫描目录：{error}").into());
                    }
                }
            });
        });
    });

    // 保持窗口运行，由 Slint 接收点击和输入事件。
    window.run()
}
