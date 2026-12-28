use ai::BrainConfig;
use sim::{run, Report, SimConfig, Stacks};
use std::{
    io::{IsTerminal, Write},
    sync::atomic::{AtomicU64, Ordering},
};

const HELP: &str = "Симуляция: ИИ против пяти ботов

  sim [--hands 1m] [--threads N] [--seed 1] [--stacks 150|random|carry] [--trials 240]
      [--session 5000] [--no-dossier] [--calibration] [--json отчёт.json]

  --hands     сколько раздач: 500k, 1m, 100m (максимум 100m)
  --stacks    стек каждого в больших блайндах, random (20–250) или carry (как в игре)
  --trials    проб Монте-Карло на одно решение
  --session   раздач в сессии; в начале сессии досье пустые
  --calibration  сравнить обещанный EV с реальным итогом по видам ходов";

fn parse_count(s: &str) -> Option<u64> {
    let s = s.to_lowercase().replace('_', "");
    let (num, mul) = match s.strip_suffix('m') {
        Some(x) => (x.to_string(), 1e6),
        None => match s.strip_suffix('k') {
            Some(x) => (x.to_string(), 1e3),
            None => (s, 1.0),
        },
    };
    num.parse::<f64>().ok().map(|x| (x * mul) as u64)
}

fn fail(msg: &str) -> ! {
    eprintln!("{msg}\n\n{HELP}");
    std::process::exit(2)
}

fn group(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

fn main() {
    let mut brain = BrainConfig::fast();
    let mut cfg = SimConfig {
        hands: 1_000_000,
        session: 5_000,
        threads: std::thread::available_parallelism().map_or(1, |n| n.get()),
        seed: 1,
        stacks: Stacks::Fixed(150),
        brain: brain.clone(),
    };
    let mut json = None;
    let mut calibrate = false;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut val = || args.next().unwrap_or_else(|| fail(&format!("после {a} нужно значение")));
        match a.as_str() {
            "--hands" => cfg.hands = parse_count(&val()).unwrap_or_else(|| fail("непонятное число раздач")),
            "--session" => cfg.session = parse_count(&val()).unwrap_or_else(|| fail("непонятный размер сессии")),
            "--threads" => cfg.threads = val().parse().unwrap_or_else(|_| fail("--threads: нужно число")),
            "--seed" => cfg.seed = val().parse().unwrap_or_else(|_| fail("--seed: нужно число")),
            "--trials" => brain.trials = val().parse().unwrap_or_else(|_| fail("--trials: нужно число")),
            "--stacks" => {
                cfg.stacks = match val().as_str() {
                    "random" => Stacks::Random,
                    "carry" => Stacks::Carry,
                    x => Stacks::Fixed(x.parse().unwrap_or_else(|_| fail("--stacks: число, random или carry"))),
                }
            }
            // Настройка мозга, для экспериментов.
            "--realize" => brain.realize = val().parse().unwrap_or_else(|_| fail("--realize: нужно число")),
            "--position" => brain.position = val().parse().unwrap_or_else(|_| fail("--position: нужно число")),
            "--margin" => brain.margin = val().parse().unwrap_or_else(|_| fail("--margin: нужно число")),
            "--z" => brain.z = val().parse().unwrap_or_else(|_| fail("--z: нужно число")),
            "--sure" => brain.sure = val().parse().unwrap_or_else(|_| fail("--sure: нужно число")),
            "--calibration" => calibrate = true,
            "--no-dossier" => brain.use_dossier = false,
            "--json" => json = Some(val()),
            "-h" | "--help" => return println!("{HELP}"),
            _ => fail(&format!("неизвестный ключ {a}")),
        }
    }
    if cfg.hands == 0 || cfg.hands > 100_000_000 || cfg.session == 0 || cfg.threads == 0 || brain.trials == 0 {
        fail("раздач должно быть от 1 до 100m, остальные числа больше нуля");
    }
    if matches!(cfg.stacks, Stacks::Fixed(x) if !(2..=10_000).contains(&x)) {
        fail("--stacks: от 2 до 10000 bb");
    }
    cfg.brain = brain;

    let t0 = std::time::Instant::now();
    let last = AtomicU64::new(0);
    let tty = std::io::stderr().is_terminal();
    let r = run(&cfg, |done, all| {
        let step = if tty { all / 200 } else { all / 10 }.max(1);
        if done / step > last.fetch_max(done / step, Ordering::Relaxed) {
            let sec = t0.elapsed().as_secs_f64();
            let left = sec / done as f64 * (all - done) as f64;
            let line = format!("{:>5.1}%  {} раздач, осталось {:.0} с", done as f64 / all as f64 * 100.0, group(done), left);
            if tty {
                eprint!("\r{line}   ");
                let _ = std::io::stderr().flush();
            } else {
                eprintln!("{line}");
            }
        }
    });
    if tty {
        eprintln!();
    }
    print(&r);
    if calibrate {
        println!("\nКалибровка, bb на ход: обещанный EV и реальный итог");
        for c in &r.calibration {
            print!("  {:<19} {:<8} {:>9}  {:+7.2}  {:+7.2}", c.kind, c.street, c.count, c.predicted, c.realized);
            if c.fold_predicted > 0.0 {
                print!("   фолд всех: {:.0}% / {:.0}%", c.fold_predicted * 100.0, c.fold_realized * 100.0);
            }
            if c.equity_predicted > 0.0 {
                print!("   вскрытие: {:.0}% / {:.0}%", c.equity_predicted * 100.0, c.equity_realized * 100.0);
            }
            println!();
        }
    }
    if let Some(p) = json {
        match std::fs::write(&p, serde_json::to_string_pretty(&r).unwrap()) {
            Ok(()) => println!("\nОтчёт сохранён: {p}"),
            Err(e) => fail(&format!("не удалось записать {p}: {e}")),
        }
    }
}

fn print(r: &Report) {
    println!("Раздач              {}", group(r.hands));
    println!("Результат ИИ        {:+.2} bb/100", r.bb_per_100);
    println!("95% интервал        {:+.2} … {:+.2} bb/100", r.ci_low, r.ci_high);
    println!("Разброс             {:.1} bb на раздачу", r.std_dev_bb_per_hand);
    println!("Худшая просадка     {:.0} bb ({:.1} стека по 150 bb)", r.max_drawdown_bb, r.max_drawdown_bb / 150.0);
    println!("Худшая сессия       {:+.0} bb за {} раздач", r.worst_session_bb, group(r.session_hands));
    println!("Минусовых сессий    {:.1}%", r.losing_sessions_pct);
    println!("VPIP / PFR          {:.1}% / {:.1}%, вскрытий {:.1}%", r.vpip, r.pfr, r.showdown_pct);
    println!("Раздачи с блефом    {} ({:+.2} bb в среднем)", group(r.bluff_hands), r.bluff_bb_per_hand);
    println!("Раздачи с ва-банком {} ({:+.2} bb в среднем)", group(r.all_in_hands), r.all_in_bb_per_hand);
    println!("Стеки {}, проб {}, досье {}, seed {}", r.stacks, r.trials, if r.dossier { "включено" } else { "выключено" }, r.seed);
    println!("Скорость            {} раздач/с, {:.0} с, потоков {}", group(r.hands_per_second as u64), r.seconds, r.threads);
    println!("Боты, bb/100:");
    for (name, v) in &r.bots_bb_per_100 {
        println!("  {name:<12} {v:+.1}");
    }
    println!();
    if r.ci_low > 0.0 {
        println!("Вывод: ИИ в плюсе, весь интервал выше нуля. Это результат против этих пяти ботов, не против людей.");
    } else if r.ci_high < 0.0 {
        println!("Вывод: ИИ ПРОИГРЫВАЕТ. Весь интервал ниже нуля.");
    } else {
        println!("Вывод: интервал накрывает ноль, выборки мало, чтобы утверждать плюс или минус.");
    }
}
