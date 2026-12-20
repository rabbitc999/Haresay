fn main() {
    let path = std::env::args().nth(1).expect("usage: check_file <file.lep>");
    let src = std::fs::read_to_string(&path).expect("read failed");
    match lepus_parser::check(&src) {
        Ok(()) => println!("OK {}", path),
        Err(e) => println!("FAIL {} => {}:{} {}", path, e.line, e.column, e.message),
    }
}
