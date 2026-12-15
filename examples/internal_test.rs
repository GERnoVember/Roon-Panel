// Testet den internen Client gegen einen lokalen Fake-Core (127.0.0.1:9332).
fn main() {
    let core = std::env::args().nth(1).unwrap();
    match roon_nowplaying::internal::read_tags("127.0.0.1", &core, |m: &str| println!("LOG {m}")) {
        Ok(tags) => for t in tags { println!("TAG {} ({:?})", t.name, t.count) },
        Err(e) => println!("FEHLER {e}"),
    }
}
