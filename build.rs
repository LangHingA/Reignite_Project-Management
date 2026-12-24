fn main() {
    // 编译 Rust 项目时，先把 Slint 界面转换为 Rust 可调用的代码。
    slint_build::compile("ui/main.slint").expect("无法编译 Reignite 界面");
}
