// Schreibtest gegen einen lokalen Fake-Core (127.0.0.1:9332).
fn main() {
    let core = "fafb763c-9ad0-4f07-887d-44e19b8374e0";
    match roon_nowplaying::internal::write_test("127.0.0.1", core, "1601aabbccdd", |m: &str| println!("LOG {m}")) {
        Ok(lines) => for l in lines { println!("OK {l}") },
        Err(e) => println!("FEHLER {e}"),
    }
}
