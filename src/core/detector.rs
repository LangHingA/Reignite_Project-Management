use std::path::Path;

// 通过常见的项目配置文件识别类型。同一个目录可以包含多种项目标记。
pub fn detect_project(dir: &Path) -> Option<String> {
    let markers = [
        ("Cargo.toml", "Rust"),
        ("package.json", "JavaScript / TypeScript"),
        ("pyproject.toml", "Python"),
        ("pom.xml", "Maven"),
        ("build.gradle", "Gradle"),
        ("build.gradle.kts", "Gradle"),
        ("go.mod", "Go"),
    ];

    let mut kinds = Vec::new();
    for (file_name, kind) in markers {
        if dir.join(file_name).is_file() && !kinds.contains(&kind) {
            kinds.push(kind);
        }
    }

    // Git 仓库可以没有上述配置文件，例如文档仓库或其他语言的项目。
    if kinds.is_empty() && dir.join(".git").exists() {
        kinds.push("Git");
    }

    if kinds.is_empty() {
        None
    } else {
        Some(kinds.join("、"))
    }
}

// 项目标记用于找边界，真正的语言则由项目里的源文件扩展名决定。
pub fn detect_language(path: &Path) -> Option<&'static str> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    match extension.as_str() {
        "rs" => Some("Rust"),
        "js" | "jsx" | "mjs" | "cjs" => Some("JavaScript"),
        "ts" | "tsx" | "mts" | "cts" => Some("TypeScript"),
        "py" | "pyw" => Some("Python"),
        "java" => Some("Java"),
        "kt" => Some("Kotlin"),
        "groovy" => Some("Groovy"),
        "go" => Some("Go"),
        "cs" => Some("C#"),
        "c" => Some("C"),
        "cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx" => Some("C++"),
        "swift" => Some("Swift"),
        "rb" => Some("Ruby"),
        "php" => Some("PHP"),
        "lua" => Some("Lua"),
        "dart" => Some("Dart"),
        "html" | "htm" => Some("HTML"),
        "css" | "scss" => Some("CSS"),
        "slint" => Some("Slint"),
        _ => None,
    }
}
