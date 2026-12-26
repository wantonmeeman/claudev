fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("bridge") => claudev::bridge::run(),
        Some("doctor") => std::process::exit(i32::from(!claudev::doctor::run(&args[1..]))),
        _ => claudev::client::run(&args),
    };
    if let Err(error) = result {
        eprintln!("claude-voice: {error}");
        std::process::exit(1);
    }
}
