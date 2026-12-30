//! List auto-detected commands without starting a CLI or reading the user's Together profile.
use std::time::Instant;
use together::{domain::Kind, engine, tr};

fn main() {
    let total = Kind::ALL.iter().filter(|kind| !kind.manual_only()).count();
    let start = Instant::now();
    let found = engine::scan();
    let products = engine::products(&found);
    let count = Kind::ALL
        .iter()
        .filter(|k| !k.manual_only() && k.product() == **k)
        .count();
    println!(
        "{}",
        tr!(
            "{} / {} products · {} / {} connections · {:.1} ms",
            products.len(),
            count,
            found.len(),
            total,
            start.elapsed().as_secs_f64() * 1000.
        )
    );
    for product in products {
        println!("{}", product.preferred().display());
        for e in product.routes() {
            println!("  {}\t{}", e.kind.protocol_label(), e.path.display());
        }
    }
}
