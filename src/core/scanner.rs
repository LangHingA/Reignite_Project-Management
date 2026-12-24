use super::detector::{detect_language, detect_project};
use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

// 扫描层保留原始路径，只有界面显示时才将它转换为文字。
pub struct Project {
    pub path: PathBuf,
    pub kind: String,
    // 集合会去重，并让每次扫描的语言显示顺序一致。
    pub languages: BTreeSet<&'static str>,
}

pub struct ScanReport {
    // 只记录扫描起点本身的类型。子目录命中时，这里仍然是 None。
    pub root_kind: Option<String>,
    pub projects: Vec<Project>,
    pub skipped_entries: usize,
}

// 这些目录通常只装依赖、构建产物、版本库数据或本地虚拟环境。
const IGNORED_DIRS: &[&str] = &[".git", "node_modules", "target", ".venv", "__pycache__"];

pub fn scan_projects(root: &Path) -> io::Result<ScanReport> {
    // 根目录打不开时直接返回错误。子目录打不开时记录一次并继续扫描。
    // 每个待扫描目录同时记住它归属的项目编号，起点还没有归属。
    let mut pending: Vec<(PathBuf, Option<usize>)> = vec![(root.to_path_buf(), None)];
    let mut report = ScanReport {
        root_kind: None,
        projects: Vec::new(),
        skipped_entries: 0,
    };

    // 用待处理列表遍历目录，避免目录太深时耗尽调用栈。
    while let Some((dir, mut project_index)) = pending.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) if dir == root => return Err(error),
            Err(_) => {
                report.skipped_entries += 1;
                continue;
            }
        };

        if let Some(kind) = detect_project(&dir) {
            // 同一次识别同时供目录判定和项目列表使用。
            if dir == root {
                report.root_kind = Some(kind.clone());
            }
            // 遇到嵌套项目时切换归属，子项目的文件独立统计。
            project_index = Some(report.projects.len());
            report.projects.push(Project {
                path: dir,
                kind,
                languages: BTreeSet::new(),
            });
        }

        for entry in entries {
            let Ok(entry) = entry else {
                report.skipped_entries += 1;
                continue;
            };
            let Ok(file_type) = entry.file_type() else {
                report.skipped_entries += 1;
                continue;
            };

            if file_type.is_file() {
                if let Some(index) = project_index
                    && let Some(language) = detect_language(Path::new(&entry.file_name()))
                {
                    report.projects[index].languages.insert(language);
                }
                continue;
            }

            // 跳过目录链接和 Windows 目录联接，防止它们指回已访问的目录。
            if !file_type.is_dir() {
                continue;
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                const REPARSE_POINT: u32 = 0x400;
                match entry.metadata() {
                    Ok(metadata) if metadata.file_attributes() & REPARSE_POINT == 0 => {}
                    Ok(_) => continue,
                    Err(_) => {
                        report.skipped_entries += 1;
                        continue;
                    }
                }
            }

            if IGNORED_DIRS
                .iter()
                .any(|name| entry.file_name().eq_ignore_ascii_case(name))
            {
                continue;
            }

            pending.push((entry.path(), project_index));
        }
    }

    // 文件系统返回的顺序不固定，按路径排序后结果更容易查找。
    report
        .projects
        .sort_by(|left, right| left.path.cmp(&right.path));
    Ok(report)
}
