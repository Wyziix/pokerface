//! Массовая симуляция: ИИ против пяти ботов на всех ядрах.
//!
//! Раздачи разбиты на независимые сессии. В начале сессии досье пустые, порядок ботов случайный.
//! Seed сессии зависит только от её номера, поэтому итог не зависит от числа потоков.

use ai::{bot_decide, Brain, BrainConfig, Dossier, Style, STYLES};
use engine::{rng::mix, Action, Chips, Hand, HandConfig, PublicEvent, Rng, SEATS};
use serde::Serialize;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Mutex,
};

pub const BB: Chips = 2_000;
pub const SB: Chips = 1_000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stacks {
    /// Каждую раздачу у всех по x bb.
    Fixed(i64),
    /// Каждую раздачу случайно от 20 до 250 bb.
    Random,
    /// Как в игре: выигранное остаётся на столе, кончился стек — новые 150 bb.
    Carry,
}

#[derive(Clone, Debug)]
pub struct SimConfig {
    pub hands: u64,
    pub session: u64,
    pub threads: usize,
    pub seed: u64,
    pub stacks: Stacks,
    pub brain: BrainConfig,
}

/// Итог куска подряд идущих раздач. Куски склеиваются без потери точности просадки.
#[derive(Clone, Copy, Debug, Default)]
pub struct Chunk {
    pub hands: u64,
    pub sum: f64,
    pub sum2: f64,
    /// Максимум и минимум накопленной суммы относительно начала куска.
    pub peak: f64,
    pub low: f64,
    pub drawdown: f64,
}

impl Chunk {
    pub fn push(&mut self, x: f64) {
        self.hands += 1;
        self.sum += x;
        self.sum2 += x * x;
        self.peak = self.peak.max(self.sum);
        self.low = self.low.min(self.sum);
        self.drawdown = self.drawdown.max(self.peak - self.sum);
    }

    pub fn join(self, next: Chunk) -> Chunk {
        Chunk {
            hands: self.hands + next.hands,
            sum: self.sum + next.sum,
            sum2: self.sum2 + next.sum2,
            peak: self.peak.max(self.sum + next.peak),
            low: self.low.min(self.sum + next.low),
            drawdown: self.drawdown.max(next.drawdown).max(self.peak - (self.sum + next.low)),
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Cal {
    n: u64,
    ev: f64,
    real: f64,
    fold: f64,
    folded: f64,
    shows: f64,
    eq: f64,
    won: f64,
}

struct Note {
    eq: f64,
    kind: usize,
    street: usize,
    ev: f64,
    invested: Chips,
    fold: f64,
    index: usize,
}

#[derive(Clone, Default)]
struct SessionOut {
    chunk: Chunk,
    bots: [f64; 5],
    vpip: u64,
    pfr: u64,
    showdowns: u64,
    bluffs: (u64, f64),
    shoves: (u64, f64),
    /// Калибровка по видам хода: обещанный EV и реальный итог после хода в bb, частота фолда всех.
    calib: [[Cal; 4]; KINDS.len()],
}

/// Виды хода в калибровке.
const KINDS: [&str; 6] = ["чек", "колл", "ставка на ценность", "блеф", "ва-банк", "фолд"];

#[derive(Clone, Debug, Serialize)]
pub struct Calibration {
    pub kind: &'static str,
    pub street: &'static str,
    pub count: u64,
    /// Средний EV, который обещал ИИ, bb.
    pub predicted: f64,
    /// Средний итог от этого момента до конца раздачи, bb.
    pub realized: f64,
    /// Как часто все сбрасывают сразу после хода: прогноз и факт.
    pub fold_predicted: f64,
    pub fold_realized: f64,
    /// Доля банка на вскрытии, если дальше ИИ не принимал решений: прогноз и факт.
    pub equity_predicted: f64,
    pub equity_realized: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Report {
    pub hands: u64,
    pub bb_per_100: f64,
    /// 95% доверительный интервал.
    pub ci_low: f64,
    pub ci_high: f64,
    pub std_dev_bb_per_hand: f64,
    pub max_drawdown_bb: f64,
    pub worst_session_bb: f64,
    pub losing_sessions_pct: f64,
    pub session_hands: u64,
    pub vpip: f64,
    pub pfr: f64,
    pub showdown_pct: f64,
    pub bluff_hands: u64,
    pub bluff_bb_per_hand: f64,
    pub all_in_hands: u64,
    pub all_in_bb_per_hand: f64,
    pub bots_bb_per_100: Vec<(String, f64)>,
    pub seconds: f64,
    pub hands_per_second: f64,
    pub threads: usize,
    pub seed: u64,
    pub trials: u32,
    pub stacks: String,
    pub dossier: bool,
    pub calibration: Vec<Calibration>,
}

fn run_session(cfg: &SimConfig, index: u64, hands: u64, brain: &mut Brain) -> SessionOut {
    let seed = mix(&[cfg.seed, index]);
    let mut rng = Rng::new(seed);
    let mut order = [0usize, 1, 2, 3, 4];
    rng.shuffle(&mut order);
    let styles: [&Style; 5] = std::array::from_fn(|i| &STYLES[order[i]]);
    // Место 0 — ИИ. Баттон ходит по кругу, поэтому позиции равномерны.
    let mut dossier = Dossier::default();
    let mut out = SessionOut::default();
    let mut notes: Vec<Note> = vec![];
    let mut kept = [150 * BB; SEATS];
    for n in 0..hands {
        let stacks: [Chips; SEATS] = std::array::from_fn(|i| match cfg.stacks {
            Stacks::Fixed(x) => x * BB,
            Stacks::Random => (20 + rng.below(231) as Chips) * BB,
            Stacks::Carry if kept[i] < if i == 0 { BB } else { 10 * BB } => 150 * BB,
            Stacks::Carry => kept[i],
        });
        let mut hand =
            Hand::new(&HandConfig { stacks, button: (n % SEATS as u64) as usize, sb: SB, bb: BB }, &mut rng);
        let mut seen = 0;
        notes.clear();
        let (mut vpip, mut pfr, mut bluff, mut shove) = (false, false, false, false);
        loop {
            for e in &hand.events()[seen..] {
                dossier.observe(e);
            }
            seen = hand.events().len();
            let Some(seat) = hand.to_act() else { break };
            let view = hand.view(seat);
            let action = if seat == 0 {
                let adv = brain.advise(&view, &dossier, rng.next_u64());
                let mut kind = match adv.action {
                    Action::Check => 0,
                    Action::Call => 1,
                    Action::RaiseTo(_) => 2,
                    Action::Fold => 5,
                };
                let (mut fold, mut eq) = (0.0, 0.0);
                if let Some(o) = adv.options.iter().find(|o| o.action == adv.action) {
                    bluff |= o.bluff;
                    fold = o.fold_all as f64;
                    eq = o.equity as f64;
                    shove |= o.all_in;
                    if o.all_in {
                        kind = 4;
                    } else if o.bluff {
                        kind = 3;
                    }
                }
                notes.push(Note {
                    kind,
                    street: view.street as usize,
                    ev: adv.ev as f64,
                    invested: view.seats[0].total,
                    fold,
                    eq,
                    index: hand.actions().len(),
                });
                if view.board.is_empty() {
                    vpip |= matches!(adv.action, Action::Call | Action::RaiseTo(_));
                    pfr |= matches!(adv.action, Action::RaiseTo(_));
                }
                adv.action
            } else {
                bot_decide(styles[seat - 1], &view, &dossier, &mut rng)
            };
            hand.apply(action).expect("игрок выбрал недопустимый ход");
        }
        let r = hand.result().unwrap();
        kept = r.stacks;
        let bb = |c: Chips| c as f64 / BB as f64;
        let mine = bb(r.net[0]);
        out.chunk.push(mine);
        for x in &notes {
            let after = &hand.actions()[x.index + 1..];
            let c = &mut out.calib[x.kind][x.street];
            c.n += 1;
            c.ev += x.ev / BB as f64;
            c.real += mine + bb(x.invested);
            c.fold += x.fold;
            c.folded += (!r.showdown && after.iter().all(|a| a.action == Action::Fold)) as u8 as f64;
            if r.showdown && x.kind != 5 && after.iter().all(|a| a.seat != 0) {
                let pot: Chips = r.pots.iter().map(|p| p.amount).sum();
                let won: Chips = r.pots.iter().flat_map(|p| &p.winners).filter(|w| w.0 == 0).map(|w| w.1).sum();
                c.shows += 1.0;
                c.eq += x.eq;
                c.won += won as f64 / pot as f64;
            }
        }
        for i in 0..5 {
            out.bots[order[i]] += bb(r.net[i + 1]);
        }
        out.vpip += vpip as u64;
        out.pfr += pfr as u64;
        out.showdowns += hand.events().iter().any(|e| matches!(e, PublicEvent::Shown { seat: 0, .. })) as u64;
        if bluff {
            out.bluffs.0 += 1;
            out.bluffs.1 += mine;
        }
        if shove {
            out.shoves.0 += 1;
            out.shoves.1 += mine;
        }
    }
    out
}

/// `progress(готово, всего)` вызывается время от времени из рабочих потоков.
pub fn run(cfg: &SimConfig, progress: impl Fn(u64, u64) + Sync) -> Report {
    let t0 = std::time::Instant::now();
    let sessions = cfg.hands.div_ceil(cfg.session);
    let next = AtomicU64::new(0);
    let done = AtomicU64::new(0);
    let all: Mutex<Vec<(u64, SessionOut)>> = Mutex::new(Vec::with_capacity(sessions as usize));
    std::thread::scope(|s| {
        for _ in 0..cfg.threads.max(1) {
            s.spawn(|| {
                let mut brain = Brain::new(cfg.brain.clone());
                let mut local = vec![];
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= sessions {
                        break;
                    }
                    let n = cfg.session.min(cfg.hands - i * cfg.session);
                    local.push((i, run_session(cfg, i, n, &mut brain)));
                    progress(done.fetch_add(n, Ordering::Relaxed) + n, cfg.hands);
                }
                all.lock().unwrap().extend(local);
            });
        }
    });
    let mut all = all.into_inner().unwrap();
    all.sort_by_key(|x| x.0);
    summarize(cfg, &all, t0.elapsed().as_secs_f64())
}

fn summarize(cfg: &SimConfig, all: &[(u64, SessionOut)], seconds: f64) -> Report {
    let mut t = Chunk::default();
    let mut bots = [0.0; 5];
    let (mut vpip, mut pfr, mut sd, mut bl, mut sh) = (0, 0, 0, (0, 0.0), (0, 0.0));
    for (_, s) in all {
        t = t.join(s.chunk);
        for i in 0..5 {
            bots[i] += s.bots[i];
        }
        vpip += s.vpip;
        pfr += s.pfr;
        sd += s.showdowns;
        bl = (bl.0 + s.bluffs.0, bl.1 + s.bluffs.1);
        sh = (sh.0 + s.shoves.0, sh.1 + s.shoves.1);
    }
    let mut calibration = vec![];
    for (k, kind) in KINDS.iter().enumerate() {
        for (st, street) in ["префлоп", "флоп", "тёрн", "ривер"].iter().enumerate() {
            let mut c = Cal::default();
            for (_, s) in all {
                let x = s.calib[k][st];
                c.n += x.n;
                c.ev += x.ev;
                c.real += x.real;
                c.fold += x.fold;
                c.folded += x.folded;
                c.shows += x.shows;
                c.eq += x.eq;
                c.won += x.won;
            }
            if c.n > 0 {
                let n = c.n as f64;
                calibration.push(Calibration {
                    kind,
                    street,
                    count: c.n,
                    predicted: c.ev / n,
                    realized: c.real / n,
                    fold_predicted: c.fold / n,
                    fold_realized: c.folded / n,
                    equity_predicted: c.eq / c.shows.max(1.0),
                    equity_realized: c.won / c.shows.max(1.0),
                });
            }
        }
    }
    let n = t.hands as f64;
    let mean = t.sum / n;
    // Раздачи внутри сессии связаны через досье, поэтому ошибку считаем по сессиям целиком.
    let k = all.len() as f64;
    let var: f64 = all.iter().map(|(_, s)| (s.chunk.sum - mean * s.chunk.hands as f64).powi(2)).sum::<f64>();
    let se = if k > 1.0 { (var * k / (k - 1.0)).sqrt() / n } else { f64::INFINITY };
    let p = 100.0 / n;
    Report {
        hands: t.hands,
        bb_per_100: mean * 100.0,
        ci_low: (mean - 1.96 * se) * 100.0,
        ci_high: (mean + 1.96 * se) * 100.0,
        std_dev_bb_per_hand: (t.sum2 / n - mean * mean).sqrt(),
        max_drawdown_bb: t.drawdown,
        worst_session_bb: all.iter().map(|(_, s)| s.chunk.sum).fold(f64::INFINITY, f64::min),
        losing_sessions_pct: all.iter().filter(|(_, s)| s.chunk.sum < 0.0).count() as f64 / k * 100.0,
        session_hands: cfg.session,
        vpip: vpip as f64 * p,
        pfr: pfr as f64 * p,
        showdown_pct: sd as f64 * p,
        bluff_hands: bl.0,
        bluff_bb_per_hand: bl.1 / bl.0.max(1) as f64,
        all_in_hands: sh.0,
        all_in_bb_per_hand: sh.1 / sh.0.max(1) as f64,
        bots_bb_per_100: (0..5).map(|i| (STYLES[i].kind.to_string(), bots[i] * p)).collect(),
        seconds,
        hands_per_second: n / seconds,
        threads: cfg.threads,
        seed: cfg.seed,
        trials: cfg.brain.trials,
        stacks: match cfg.stacks {
            Stacks::Fixed(x) => format!("{x} bb"),
            Stacks::Random => "20–250 bb, случайно".into(),
            Stacks::Carry => "переходят из раздачи в раздачу".into(),
        },
        dossier: cfg.brain.use_dossier,
        calibration,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drawdown_survives_joining() {
        let mut rng = Rng::new(3);
        let xs: Vec<f64> = (0..5000).map(|_| rng.range(-1.0, 1.02) as f64).collect();
        let mut whole = Chunk::default();
        xs.iter().for_each(|&x| whole.push(x));
        let mut joined = Chunk::default();
        for part in xs.chunks(37) {
            let mut c = Chunk::default();
            part.iter().for_each(|&x| c.push(x));
            joined = joined.join(c);
        }
        assert_eq!(whole.hands, joined.hands);
        assert!((whole.drawdown - joined.drawdown).abs() < 1e-6);
        assert!((whole.sum - joined.sum).abs() < 1e-6);
        // прямой пересчёт
        let (mut sum, mut peak, mut dd) = (0.0f64, 0.0f64, 0.0f64);
        for x in xs {
            sum += x;
            peak = peak.max(sum);
            dd = dd.max(peak - sum);
        }
        assert!((dd - whole.drawdown).abs() < 1e-9);
    }

    #[test]
    fn result_does_not_depend_on_threads() {
        let mut cfg = SimConfig {
            hands: 2_000,
            session: 250,
            threads: 1,
            seed: 5,
            stacks: Stacks::Random,
            brain: BrainConfig { trials: 60, ..BrainConfig::fast() },
        };
        let a = run(&cfg, |_, _| {});
        cfg.threads = 4;
        let b = run(&cfg, |_, _| {});
        assert_eq!(a.bb_per_100, b.bb_per_100);
        assert_eq!(a.max_drawdown_bb, b.max_drawdown_bb);
        // игра с нулевой суммой
        let total: f64 = a.bots_bb_per_100.iter().map(|b| b.1).sum::<f64>() + a.bb_per_100;
        assert!(total.abs() < 1e-6);
    }
}
