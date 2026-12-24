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

// 保留主分支的错误分类和路径信息，而不是只返回失败数量。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanErrorKind {
    PermissionDenied,
    NotFound,
    Other,
}

#[derive(Debug)]
pub struct ScanError {
    pub path: PathBuf,
    pub kind: ScanErrorKind,
    pub message: String,
}

impl ScanError {
    fn new(path: PathBuf, error: io::Error) -> Self {
        let kind = match error.kind() {
            io::ErrorKind::PermissionDenied => ScanErrorKind::PermissionDenied,
            io::ErrorKind::NotFound => ScanErrorKind::NotFound,
            _ => ScanErrorKind::Other,
        };
        Self {
            path,
            kind,
            message: error.to_string(),
        }
    }
}

pub struct ScanReport {
    // 只记录扫描起点本身的类型。子目录命中时，这里仍然是 None。
    pub root_kind: Option<String>,
    pub projects: Vec<Project>,
    pub errors: Vec<ScanError>,
}

// 这些目录通常只装依赖、构建产物、版本库数据或本地虚拟环境。
const IGNORED_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    ".venv",
    "venv",
    "__pycache__",
    "dist",
    "build",
];

pub fn scan_projects(root: &Path) -> io::Result<ScanReport> {
    // 根目录打不开时直接返回错误。子目录打不开时记录错误详情并继续扫描。
    // 每个待扫描目录同时记住它归属的项目编号，起点还没有归属。
    let mut pending: Vec<(PathBuf, Option<usize>)> = vec![(root.to_path_buf(), None)];
    let mut report = ScanReport {
        root_kind: None,
        projects: Vec::new(),
        errors: Vec::new(),
    };

    // 用待处理列表遍历目录，避免目录太深时耗尽调用栈。
    while let Some((dir, mut project_index)) = pending.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) if dir == root => return Err(error),
            Err(error) => {
                report.errors.push(ScanError::new(dir, error));
                continue;
            }
        };

        // 先收集当前目录的真实条目，再识别项目归属；不重复读取目录。
        let mut readable = Vec::new();
        let mut files = BTreeSet::new();
        let mut has_git = false;
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    report.errors.push(ScanError::new(dir.clone(), error));
                    continue;
                }
            };
            let file_type = match entry.file_type() {
                Ok(file_type) => file_type,
                Err(error) => {
                    report.errors.push(ScanError::new(entry.path(), error));
                    continue;
                }
            };
            let name = entry.file_name();
            if file_type.is_file() {
                files.insert(name.to_string_lossy().to_lowercase());
            }
            if (file_type.is_file() || file_type.is_dir()) && name == ".git" {
                has_git = true;
            }
            readable.push((entry, file_type));
        }

        if let Some(kind) = detect_project(&files, has_git) {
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

        for (entry, file_type) in readable {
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
                    Err(error) => {
                        report.errors.push(ScanError::new(entry.path(), error));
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "reignite-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }

        fn file(&self, relative: &str) {
            let path = self.0.join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "").unwrap();
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn recognizes_marker_union_and_sorts_by_path() {
        let fixture = Fixture::new();
        for (path, _) in [
            ("a/Cargo.toml", "Rust"),
            ("b/CMakeLists.txt", "CMake"),
            ("c/setup.py", "Python"),
            ("d/mix.exs", "Elixir"),
            ("e/Gemfile", "Ruby"),
            ("f/app.SLN", "Visual Studio"),
            ("g/pom.xml", "Maven"),
            ("h/build.gradle.kts", "Gradle"),
            ("i/go.mod", "Go"),
            ("j/package.json", "JavaScript / TypeScript"),
            ("k/pyproject.toml", "Python"),
            ("l/.git", "Git"),
        ] {
            fixture.file(path);
        }
        let report = scan_projects(&fixture.0).unwrap();
        assert_eq!(report.root_kind, None);
        assert!(report.errors.is_empty());
        assert_eq!(
            report
                .projects
                .iter()
                .map(|p| p.kind.as_str())
                .collect::<Vec<_>>(),
            vec![
                "Rust",
                "CMake",
                "Python",
                "Elixir",
                "Ruby",
                "Visual Studio",
                "Maven",
                "Gradle",
                "Go",
                "JavaScript / TypeScript",
                "Python",
                "Git"
            ]
        );
    }

    #[test]
    fn identifies_root_and_keeps_nested_languages_separate() {
        let fixture = Fixture::new();
        fixture.file("Cargo.toml");
        fixture.file("src/main.RS");
        fixture.file("src/window.slint");
        fixture.file("web/package.json");
        fixture.file("web/index.ts");
        fixture.file("web/index.css");
        let report = scan_projects(&fixture.0).unwrap();
        assert_eq!(report.root_kind.as_deref(), Some("Rust"));
        assert_eq!(report.projects.len(), 2);
        assert_eq!(
            report.projects[0].languages,
            BTreeSet::from(["Rust", "Slint"])
        );
        assert_eq!(
            report.projects[1].languages,
            BTreeSet::from(["CSS", "TypeScript"])
        );
    }

    #[test]
    fn skips_dependencies_build_outputs_and_fake_markers() {
        let fixture = Fixture::new();
        fixture.file("actual/Cargo.toml");
        fixture.file("actual/src/main.rs");
        for ignored in [
            ".git",
            "NODE_MODULES",
            "target",
            ".venv",
            "venv",
            "__pycache__",
            "dist",
            "build",
        ] {
            fixture.file(&format!("actual/{ignored}/project/package.json"));
            fixture.file(&format!("actual/{ignored}/file.py"));
        }
        fs::create_dir_all(fixture.0.join("fake/Cargo.toml")).unwrap();
        let report = scan_projects(&fixture.0).unwrap();
        assert_eq!(report.projects.len(), 1);
        assert_eq!(report.projects[0].path, fixture.0.join("actual"));
        assert_eq!(report.projects[0].languages, BTreeSet::from(["Rust"]));
    }

    #[test]
    fn root_errors_are_not_reported_as_empty_success() {
        let fixture = Fixture::new();
        let error = scan_projects(&fixture.0.join("missing")).err().unwrap();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        let record = ScanError::new(
            fixture.0.clone(),
            io::Error::from(io::ErrorKind::PermissionDenied),
        );
        assert_eq!(record.kind, ScanErrorKind::PermissionDenied);
        assert_eq!(record.path, fixture.0);
        assert!(!record.message.is_empty());
    }

    #[test]
    fn merges_multiple_markers_without_duplicate_kinds() {
        let fixture = Fixture::new();
        fixture.file("Cargo.toml");
        fixture.file("pyproject.toml");
        fixture.file("setup.py");
        let report = scan_projects(&fixture.0).unwrap();
        assert_eq!(report.root_kind.as_deref(), Some("Rust、Python"));
        assert_eq!(report.projects.len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn partial_permission_failure_preserves_readable_projects() {
        use std::os::unix::fs::PermissionsExt;

        let fixture = Fixture::new();
        fixture.file("readable/Cargo.toml");
        fixture.file("blocked/go.mod");
        let blocked = fixture.0.join("blocked");
        fs::set_permissions(&blocked, fs::Permissions::from_mode(0o000)).unwrap();
        let denied = fs::read_dir(&blocked).is_err();
        let result = scan_projects(&fixture.0);
        fs::set_permissions(&blocked, fs::Permissions::from_mode(0o700)).unwrap();
        let report = result.unwrap();

        assert!(
            report
                .projects
                .iter()
                .any(|p| p.path == fixture.0.join("readable"))
        );
        // Administrator accounts may read mode-000 directories.
        if denied {
            assert_eq!(report.projects.len(), 1);
            assert_eq!(report.errors.len(), 1);
            assert_eq!(report.errors[0].path, blocked);
            assert_eq!(report.errors[0].kind, ScanErrorKind::PermissionDenied);
        }
    }

    #[cfg(unix)]
    #[test]
    fn preserves_selected_path_with_trailing_space() {
        let fixture = Fixture::new();
        fixture.file("project /Cargo.toml");
        fixture.file("project /main.rs");
        let report = scan_projects(&fixture.0.join("project ")).unwrap();
        assert_eq!(report.root_kind.as_deref(), Some("Rust"));
        assert_eq!(report.projects[0].path, fixture.0.join("project "));
    }

    #[cfg(unix)]
    #[test]
    fn does_not_follow_directory_symlink_cycles() {
        let fixture = Fixture::new();
        fixture.file("Cargo.toml");
        std::os::unix::fs::symlink(&fixture.0, fixture.0.join("loop")).unwrap();
        let report = scan_projects(&fixture.0).unwrap();
        assert_eq!(report.projects.len(), 1);
    }
}
