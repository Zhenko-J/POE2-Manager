//! Shows how copied items are read: `cargo run -p poe2-lang --example translate -- <files>`.

fn main() -> std::io::Result<()> {
    for path in std::env::args().skip(1) {
        let read = poe2_lang::to_english(&std::fs::read_to_string(&path)?);
        let language = read.language.unwrap_or("English or unknown");
        println!("== {path} ({language})\n{}", read.text);
        for line in &read.unread {
            println!("   not read: {line}");
        }
        if !read.same_name.is_empty() {
            println!("   same name: {}", read.same_name.join(", "));
        }
    }
    Ok(())
}
