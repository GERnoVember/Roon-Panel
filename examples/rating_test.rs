// Bewertung gegen einen lokalen Fake-Core (127.0.0.1:9332) lesen und setzen.
use roon_nowplaying::internal::*;
fn main() {
    let core = "fafb763c-9ad0-4f07-887d-44e19b8374e0";
    let e = Expect { title: std::env::args().nth(1).unwrap_or("Wheelchair".into()), length: Some(451.0) };
    let log = |m: &str| println!("  LOG {m}");
    println!("lesen: {:?}", read_rating("127.0.0.1", core, "1601aabbccdd", &e, log));
    for st in [Some(4), Some(3), Some(3), None] {
        println!("setzen {st:?}: {:?}", set_rating("127.0.0.1", core, "1601aabbccdd", &e, st, log));
    }
    println!("lesen: {:?}", read_rating("127.0.0.1", core, "1601aabbccdd", &e, log));
}
