mod catalog;
mod spoof;
mod ui;

use std::time::{Duration, Instant};

const USAGE: &str = "\
yorha-spoofer — run stand-in processes that Discord detects as games

USAGE:
  yorha-spoofer                         open the window
  yorha-spoofer search <query>          list matching games and their executables
  yorha-spoofer start <id|name> [opts]  run a stand-in until Ctrl-C (or --minutes)
      --exe <n>        use executable entry n (from `search`) instead of the auto-pick
      --minutes <m>    stop after m minutes
      --no-window      run the stand-in without its small window
  yorha-spoofer refresh                 re-download Discord's detectable list
";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        None => ui::run(),
        Some("search") => search(&args[1..].join(" ")),
        Some("start") => start(&args[1..]),
        Some("refresh") => catalog::load(true).map(|c| println!("{} games from {}", c.games.len(), c.source)),
        Some("-h" | "--help" | "help") => {
            print!("{USAGE}");
            Ok(())
        }
        Some(other) => Err(format!("unknown command {other:?}\n\n{USAGE}")),
    };
    if let Err(e) = result {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn describe(exe: &catalog::Executable) -> String {
    let mut s = format!("[{}] {}", exe.os, exe.name);
    if let Some(a) = &exe.arguments {
        s += &format!("  args: {a}");
    }
    if exe.is_launcher {
        s += "  (launcher)";
    }
    s
}

fn search(query: &str) -> Result<(), String> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Err("search needs a query".into());
    }
    let cat = catalog::load(false)?;
    let hits: Vec<_> = cat
        .games
        .iter()
        .filter(|g| g.name.to_lowercase().contains(&q) || g.aliases.iter().any(|a| a.to_lowercase().contains(&q)))
        .take(50)
        .collect();
    for g in &hits {
        let pick = spoof::auto_pick(g);
        println!("{}  {}", g.id, g.name);
        for (i, exe) in g.executables.iter().enumerate() {
            let mark = if Some(i) == pick { "*" } else { " " };
            println!("   {mark}{i:>2} {}", describe(exe));
        }
    }
    println!("{} match(es); * marks the auto-pick", hits.len());
    Ok(())
}

fn start(args: &[String]) -> Result<(), String> {
    let mut target = Vec::new();
    let mut exe_index = None;
    let mut minutes = None;
    let mut window = true;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--exe" => exe_index = Some(it.next().and_then(|v| v.parse::<usize>().ok()).ok_or("--exe needs a number")?),
            "--minutes" => {
                minutes = Some(it.next().and_then(|v| v.parse::<f64>().ok()).ok_or("--minutes needs a number")?)
            }
            "--no-window" => window = false,
            _ => target.push(a.clone()),
        }
    }
    let target = target.join(" ");
    if target.is_empty() {
        return Err("start needs a game id or name".into());
    }

    let cat = catalog::load(false)?;
    let lower = target.to_lowercase();
    let game = cat
        .games
        .iter()
        .find(|g| g.id == target)
        .or_else(|| cat.games.iter().find(|g| g.name.to_lowercase() == lower))
        .ok_or_else(|| format!("no game with id or exact name {target:?}; try `search`"))?;

    let index = match exe_index {
        Some(i) => i,
        None => spoof::auto_pick(game).ok_or("no usable executable entry for this game")?,
    };
    let plan = spoof::plan(game, index)?;
    println!("{} ({})", game.name, game.id);
    println!("  entry  {}", plan.entry);
    println!("  path   {}", plan.exe_path.display());
    let mut running = spoof::start(plan, window)?;
    println!("  pid    {}  — Ctrl-C to stop", running.pid());

    let deadline = minutes.map(|m| Instant::now() + Duration::from_secs_f64(m * 60.0));
    loop {
        std::thread::sleep(Duration::from_secs(1));
        if let Some(status) = running.exited() {
            return Err(format!("stand-in exited: {status}"));
        }
        let secs = running.started.elapsed().as_secs();
        print!("\r  up     {}", spoof::fmt_elapsed(secs));
        use std::io::Write;
        let _ = std::io::stdout().flush();
        if deadline.is_some_and(|d| Instant::now() >= d) {
            println!("\n  time's up, stopping");
            running.stop();
            return Ok(());
        }
    }
}
