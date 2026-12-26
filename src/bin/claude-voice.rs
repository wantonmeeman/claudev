fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("bridge") => claudev::bridge::run(),
        _ => Err("usage: claude-voice bridge".into()),
    };
    if let Err(error) = result {
        eprintln!("claude-voice: {error}");
        std::process::exit(1);
    }
}
