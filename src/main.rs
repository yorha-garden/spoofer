mod catalog;
mod spoof;

fn main() {
    let cat = catalog::load(false).unwrap();
    let n = cat.games.iter().filter(|g| spoof::auto_pick(g).is_some()).count();
    println!("{n} of {} games have a usable entry", cat.games.len());
}
