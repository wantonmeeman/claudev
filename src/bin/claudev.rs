fn main() {
    match claudev::host::run(std::env::args().skip(1).collect()) {
        Ok(code) => std::process::exit(code), // the keyboard thread is blocked in a console read
        Err(error) => {
            eprintln!("claudev: {error}");
            std::process::exit(1);
        }
    }
}
