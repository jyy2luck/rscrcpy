fn main() {
    if let Err(error) = rscrcpy_lib::run() {
        eprintln!("Rscrcpy 启动失败：{error}");
        std::process::exit(1);
    }
}
