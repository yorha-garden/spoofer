mod catalog;

fn main() {
    match catalog::load(false) {
        Ok(c) => println!("{} games from {}", c.games.len(), c.source),
        Err(e) => eprintln!("error: {e}"),
    }
}
