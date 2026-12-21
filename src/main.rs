mod catalog;
mod registered;
mod spoof;
mod steam;
mod ui;

use catalog::Route;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const USAGE: &str = "\
yorha-spoofer — run stand-in processes that Discord detects as games

USAGE:
  yorha-spoofer                         open the window
  yorha-spoofer search <query>          search by name, alias, Discord app ID or Xbox ID
  yorha-spoofer start <id|name> [opts]  run a desktop entry by Discord app ID, Xbox ID or exact name
      --exe <n>        use executable entry n (from `search`) instead of the auto-pick
      --steam          allow temporary Steam metadata for games marked Steam ID
      --register       add a game marked Registered Games to Discord (restarts Discord once)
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
    let mut count = 0;
    for g in cat.games.iter().filter(|g| g.matches(&q)).take(50) {
        count += 1;
        println!("{}  {}", g.id, g.name);
        if !g.stores.xbox.is_empty() {
            println!("    Xbox: {}", g.stores.xbox.join(", "));
        }
        match g.route() {
            Route::Desktop => {}
            Route::SteamId(id) => {
                println!("    Steam ID {id}: use start with --steam (requires no existing Steam folder).");
                continue;
            }
            Route::Registered => {
                let registered = spoof::selected_plan(g, None)
                    .ok()
                    .and_then(|p| p.bundle)
                    .is_some_and(|b| registered::is_registered(&b, &g.id));
                if registered {
                    println!("    Registered Games: added to Discord; start it like any game.");
                } else {
                    println!("    Registered Games: use start with --register (restarts Discord once).");
                }
                continue;
            }
        }
        let pick = spoof::auto_pick(g);
        for (i, exe) in g.executables.iter().enumerate() {
            let mark = if Some(i) == pick { "*" } else { " " };
            println!("   {mark}{i:>2} {}", describe(exe));
        }
    }
    println!("{count} match(es); * marks the auto-pick");
    Ok(())
}

static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn request_stop(_: libc::c_int) {
    STOP.store(true, Ordering::Relaxed);
}

fn start(args: &[String]) -> Result<(), String> {
    let mut target = Vec::new();
    let mut exe_index = None;
    let mut minutes = None;
    let mut window = true;
    let mut allow_steam = false;
    let mut allow_register = false;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--exe" => exe_index = Some(it.next().and_then(|v| v.parse::<usize>().ok()).ok_or("--exe needs a number")?),
            "--minutes" => {
                minutes = Some(it.next().and_then(|v| v.parse::<f64>().ok()).ok_or("--minutes needs a number")?)
            }
            "--no-window" => window = false,
            "--steam" => allow_steam = true,
            "--register" => allow_register = true,
            _ => target.push(a.clone()),
        }
    }
    let target = target.join(" ");
    if target.is_empty() {
        return Err("start needs a game id or name".into());
    }

    let cat = catalog::load(false)?;
    let game = cat.target(&target).ok_or_else(|| format!("no game with id or exact name {target:?}; try `search`"))?;
    let plan = spoof::selected_plan(game, exe_index)?;
    if let (Route::Registered, Some(bundle)) = (plan.route, &plan.bundle)
        && !registered::is_registered(bundle, &game.id)
    {
        if !allow_register {
            return Err("Pass --register to add the game to Discord's Registered Games. Discord restarts once.".into());
        }
        println!("Adding {} to Discord's Registered Games…", game.name);
        if !registered::register(bundle, &game.id, &game.name)? {
            println!("Discord was not running. Open it to load the game.");
        }
    }
    if let Route::SteamId(_) = plan.route {
        if !allow_steam {
            return Err("Pass --steam to use temporary library metadata. Keep Steam closed while running.".into());
        }
        // Let the normal stop path remove the temporary library on terminal interrupts.
        for sig in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
            if unsafe { libc::signal(sig, request_stop as *const () as libc::sighandler_t) } == libc::SIG_ERR {
                return Err(std::io::Error::last_os_error().to_string());
            }
        }
    }
    println!("{} ({})", game.name, game.id);
    println!("  entry  {}", plan.entry);
    println!("  path   {}", plan.exe_path.display());
    let mut running = spoof::start(plan, window)?;
    println!("  pid    {}  — Ctrl-C to stop", running.pid());

    let deadline = minutes.map(|m| Instant::now() + Duration::from_secs_f64(m * 60.0));
    loop {
        std::thread::sleep(Duration::from_secs(1));
        if STOP.load(Ordering::Relaxed) {
            running.stop();
            return Ok(());
        }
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
