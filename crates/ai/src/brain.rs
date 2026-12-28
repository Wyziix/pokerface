//! Решение ИИ: диапазоны соперников -> Монте-Карло -> EV каждого действия -> лучший ход.
//!
//! За один прогон Монте-Карло на каждую пробу раздаём соперникам карты из их диапазонов,
//! докладываем борд и для каждого варианта хода смотрим, кто ответит, а кто сбросит.
//! Все варианты считаются на одних и тех же пробах, поэтому сравнение между ними точнее.

use crate::{
    combos::{draw_bonus, preflop_strength, BoardStrength, COMBOS, N},
    dossier::{bet_ratio, Dossier, Facing, FoldModel, Read, Stats},
    range::{self, Weights},
};
use engine::{cards::mask, eval::evaluate_mask, Action, Chips, PlayerView, Rng, Street, SEATS};
use std::{
    rc::Rc,
    time::{Duration, Instant},
};

#[derive(Clone, Debug)]
pub struct BrainConfig {
    pub trials: u32,
    /// Размер таблицы выборки из диапазона.
    pub table: usize,
    pub deadline: Duration,
    /// Каждые столько проб проверяем, не очевидно ли уже решение. Если да, счёт прекращается.
    pub check: u32,
    /// Во сколько стандартных ошибок лучший ход должен обгонять остальные, чтобы остановиться.
    pub sure: f32,
    /// Насколько сильные руки зарабатывают на следующих улицах, а слабые теряют.
    pub realize: f32,
    /// Поправка за позицию.
    pub position: f32,
    /// Запас на ошибку модели, доля рискуемых фишек.
    pub margin: f32,
    /// Сколько стандартных ошибок вычитать из EV блефа и ва-банка.
    pub z: f32,
    pub use_dossier: bool,
}

impl BrainConfig {
    /// Для игры за столом: много проб, ответ за десятки миллисекунд.
    pub fn table() -> Self {
        BrainConfig { trials: 60_000, table: 16_384, deadline: Duration::from_millis(180), check: 8_192, ..Self::fast() }
    }
    /// Для массовой симуляции.
    pub fn fast() -> Self {
        BrainConfig {
            trials: 240,
            table: 1024,
            deadline: Duration::from_secs(3600),
            check: u32::MAX,
            sure: 4.0,
            realize: 0.5,
            position: 0.08,
            margin: 0.08,
            z: 1.5,
            use_dossier: true,
        }
    }
}

/// Посчитанный вариант хода.
#[derive(Clone, Copy, Debug)]
pub struct Option_ {
    pub action: Action,
    pub ev: f32,
    pub se: f32,
    /// Доля банка, которую рука забирает на вскрытии против ответивших.
    pub equity: f32,
    /// Вероятность, что все сбросят.
    pub fold_all: f32,
    pub bluff: bool,
    pub all_in: bool,
}

#[derive(Clone, Debug)]
pub struct Advice {
    pub action: Action,
    /// Шанс забрать банк на вскрытии против тех, кто останется, если уравнять или сделать чек.
    pub win: f32,
    /// Сколько процентов нужно для безубыточного колла. None, если платить не надо.
    pub pot_odds: Option<f32>,
    pub ev: f32,
    pub options: Vec<Option_>,
    /// Вероятность, что последняя ставка соперника — блеф.
    pub bluff_prob: Option<f32>,
    pub reason: String,
    /// Соперник, на которого стоит смотреть.
    pub focus: Option<usize>,
    pub trials: u32,
    pub elapsed: Duration,
}

/// Диапазон, готовый к быстрой выборке.
struct Sampler {
    /// Индексы комбинаций, каждая повторяется пропорционально весу.
    table: Vec<u16>,
    /// Место комбинации внутри диапазона соперника, 0 = худшая.
    quantile: Weights,
}

struct Opp {
    seat: usize,
    range: Rc<Sampler>,
    total: f32,
    stack: f32,
    pending: bool,
    read: Read,
    folds: FoldModel,
    acted: bool,
    checked: bool,
    invested: u8,
}

struct Plan {
    action: Action,
    /// Сколько фишек вкладываем этим ходом.
    cost: f32,
    /// Весь вклад после хода.
    total: f32,
    fold: [f32; SEATS],
    reraise: [f32; SEATS],
    /// Рампа «сила руки -> шанс ответить», посчитанная заранее из `fold`.
    from: [f32; SEATS],
    slope: [f32; SEATS],
    all_in: bool,
}

impl Plan {
    fn prepare(&mut self) {
        for k in 0..SEATS {
            let f = self.fold[k];
            let hw = f.min(1.0 - f).clamp(0.005, 0.12);
            self.from[k] = f - hw;
            self.slope[k] = 0.5 / hw;
        }
    }
}

#[derive(Default, Clone, Copy)]
struct Acc {
    ret: f64,
    ret2: f64,
    called_ret: f64,
    share: f64,
    called: f64,
}

pub struct Brain {
    pub cfg: BrainConfig,
    cache: Vec<BoardStrength>,
}

/// Позиция 0..1 по порядку хода после флопа: 1 — баттон.
pub fn lateness(view: &PlayerView, seat: usize) -> f32 {
    let order = |s: usize| (s + SEATS - view.button - 1) % SEATS;
    let dealt: Vec<usize> = (0..SEATS).filter(|&s| view.seats[s].dealt).collect();
    let before = dealt.iter().filter(|&&s| order(s) < order(seat)).count();
    before as f32 / (dealt.len() - 1).max(1) as f32
}

impl Brain {
    pub fn new(cfg: BrainConfig) -> Self {
        Brain { cfg, cache: vec![BoardStrength::preflop()] }
    }

    fn strength(&mut self, board: u64) -> usize {
        if let Some(i) = self.cache.iter().position(|b| b.board == board) {
            return i;
        }
        if self.cache.len() > 6 {
            self.cache.truncate(1);
        }
        self.cache.push(BoardStrength::new(board));
        self.cache.len() - 1
    }

    /// Диапазон соперника по всем его ходам в раздаче.
    fn villain_range(&mut self, view: &PlayerView, seat: usize, read: &Read) -> Weights {
        let dead = mask(&view.hole) | mask(&view.board);
        let late = lateness(view, seat);
        let mut w = range::full(dead);
        for a in view.actions.iter().filter(|a| a.seat == seat) {
            let b = self.strength(mask(&view.board[..a.street.board_len()]));
            range::update(&mut w, a, read, &self.cache[b], late);
        }
        w
    }

    fn sampler(&mut self, view: &PlayerView, w: &Weights, rng: &mut Rng) -> Sampler {
        let cur = self.strength(mask(&view.board));
        let quantile = range::quantiles(w, &self.cache[cur]);
        // Систематическая выборка: каждая комбинация попадает в таблицу пропорционально весу.
        let n = self.cfg.table;
        let sum: f32 = w.iter().sum();
        let stepw = sum / n as f32;
        let mut table = Vec::with_capacity(n + 1);
        let mut next = rng.f32() * stepw;
        let mut cum = 0.0f32;
        for (i, &x) in w.iter().enumerate() {
            cum += x;
            while next < cum && table.len() < n {
                table.push(i as u16);
                next += stepw;
            }
        }
        Sampler { table, quantile }
    }

    /// `fresh` — общий диапазон всех, кто в раздаче ещё не ходил: он у них одинаковый.
    fn opponent(
        &mut self,
        view: &PlayerView,
        seat: usize,
        stats: &Stats,
        fresh: &mut Option<Rc<Sampler>>,
        rng: &mut Rng,
    ) -> (Opp, Option<Weights>) {
        let read = stats.read();
        let silent = !view.actions.iter().any(|a| a.seat == seat);
        let (range, w) = match fresh {
            Some(r) if silent => (r.clone(), None),
            _ => {
                let w = self.villain_range(view, seat, &read);
                let r = Rc::new(self.sampler(view, &w, rng));
                if silent {
                    *fresh = Some(r.clone());
                }
                (r, Some(w))
            }
        };
        let sv = view.seats[seat];
        let opp = Opp {
            seat,
            range,
            total: sv.total as f32,
            stack: sv.stack as f32,
            pending: sv.pending,
            read,
            folds: stats.folds,
            acted: view.actions.iter().any(|a| a.seat == seat && a.street == view.street),
            checked: view
                .actions
                .iter()
                .any(|a| a.seat == seat && a.street == view.street && a.action == Action::Check),
            invested: view
                .actions
                .iter()
                .filter(|a| a.seat == seat && a.street > Street::Preflop && a.paid > 0)
                .count() as u8,
        };
        (opp, w)
    }

    /// Вероятность фолда соперника, если уровень ставки станет `level` (на этой улице).
    fn fold_prob(view: &PlayerView, o: &Opp, level: Chips, pot: Chips, raises_after: u8, vs: usize) -> f32 {
        let sv = &view.seats[o.seat];
        let price = (level - sv.bet).min(sv.stack);
        if price <= 0 || sv.stack == 0 {
            return 0.0;
        }
        if raises_after == 0 {
            // Без рейзов: вопрос только в том, войдёт ли он в банк.
            return 1.0 - o.read.vpip * (0.8 + 0.45 * lateness(view, o.seat));
        }
        o.folds.predict(&Facing {
            street: view.street,
            raises: raises_after,
            acted: o.acted,
            ratio: bet_ratio(price, pot),
            cost_bb: price as f32 / view.bb as f32,
            vs,
            checked: o.checked,
            invested: o.invested,
        })
    }

    fn plans(&self, view: &PlayerView, opps: &[Opp]) -> Vec<Plan> {
        let me = view.seats[view.seat];
        let l = view.legal;
        let raises = view.actions.iter().filter(|a| a.street == view.street && a.is_raise()).count() as u8;
        let aggressor = view
            .actions
            .iter()
            .rev()
            .find(|a| a.street == view.street && a.is_raise())
            .map_or(view.seat, |a| a.seat);
        let mut plans: Vec<Plan> = Vec::with_capacity(8);
        // Чек или колл
        let level = if l.can_check { me.bet } else { me.bet + l.call };
        let mut p = Plan {
            action: if l.can_check { Action::Check } else { Action::Call },
            cost: l.call as f32,
            total: (me.total + l.call) as f32,
            fold: [0.0; SEATS],
            reraise: [0.0; SEATS],
                from: [0.0; SEATS],
                slope: [0.0; SEATS],
            all_in: l.call > 0 && l.call == me.stack,
        };
        for (k, o) in opps.iter().enumerate() {
            if o.pending && view.current_bet > view.seats[o.seat].bet {
                p.fold[k] = Self::fold_prob(view, o, level.max(view.current_bet), view.pot + l.call, raises, aggressor);
            }
        }
        plans.push(p);
        if !l.can_raise {
            return plans;
        }
        let pot_after_call = (view.pot + l.call) as f32;
        let bb = view.bb as f32;
        let limpers =
            view.actions.iter().filter(|a| a.street == Street::Preflop && a.action == Action::Call).count() as f32;
        let mut sizes: Vec<f32> = Vec::with_capacity(8);
        if view.street == Street::Preflop {
            if raises == 0 {
                sizes.extend([2.5, 3.5, 5.0].map(|m| (m + limpers) * bb));
            } else {
                sizes.extend([2.4, 3.0, 3.8].map(|m| m * view.current_bet as f32));
            }
        } else {
            sizes.extend([0.33, 0.5, 0.75, 1.0, 1.5].map(|m| view.current_bet as f32 + m * pot_after_call));
        }
        let unit = (view.sb / 2).max(1);
        let mut tos: Vec<Chips> = sizes.iter().map(|&s| (s as Chips + unit / 2) / unit * unit).collect();
        // Если рейз съедает почти весь стек, это уже ва-банк.
        let commit = me.bet + me.stack * 7 / 10;
        tos.iter_mut().for_each(|t| {
            if *t >= commit {
                *t = l.max_raise_to
            }
            *t = (*t).clamp(l.min_raise_to, l.max_raise_to)
        });
        tos.push(l.max_raise_to);
        tos.sort_unstable();
        tos.dedup();
        for to in tos {
            let cost = to - me.bet;
            let mut p = Plan {
                action: Action::RaiseTo(to),
                cost: cost as f32,
                total: (me.total + cost) as f32,
                fold: [0.0; SEATS],
                reraise: [0.0; SEATS],
                from: [0.0; SEATS],
                slope: [0.0; SEATS],
                all_in: cost == me.stack,
            };
            for (k, o) in opps.iter().enumerate() {
                p.fold[k] = Self::fold_prob(view, o, to, view.pot + cost, raises + 1, view.seat);
                let sv = &view.seats[o.seat];
                if !p.all_in && sv.bet + sv.stack > to {
                    p.reraise[k] = if view.street == Street::Preflop {
                        if raises == 0 { o.read.threebet } else { o.read.threebet * 0.6 }
                    } else {
                        o.read.raise_post
                    };
                }
            }
            plans.push(p);
        }
        plans
    }

    pub fn advise(&mut self, view: &PlayerView, dossier: &Dossier, seed: u64) -> Advice {
        let t0 = Instant::now();
        let mut rng = Rng::new(seed);
        let co = &*COMBOS;
        let me = view.seats[view.seat];
        let empty = Dossier::default();
        let dossier = if self.cfg.use_dossier { dossier } else { &empty };
        let villains: Vec<usize> = (0..SEATS).filter(|&s| s != view.seat && view.seats[s].live()).collect();
        let aggressor =
            view.actions.iter().rev().find(|a| a.is_raise() && a.street == view.street && a.seat != view.seat);
        let mut bluff_prob = None;
        let mut opps: Vec<Opp> = Vec::with_capacity(villains.len());
        let mut fresh = None;
        for &s in &villains {
            let (o, w) = self.opponent(view, s, &dossier.seats[s], &mut fresh, &mut rng);
            let bettor = view.street > Street::Preflop && !view.legal.can_check && aggressor.is_some_and(|a| a.seat == s);
            if let (true, Some(w)) = (bettor, w) {
                let cur = self.strength(mask(&view.board));
                let eff = &self.cache[cur].eff;
                let (mut weak, mut all) = (0.0, 0.0);
                for i in 0..N {
                    all += w[i];
                    weak += w[i] * (eff[i] < 0.5) as u8 as f32;
                }
                bluff_prob = Some(weak / all);
            }
            opps.push(o);
        }
        let mut plans = self.plans(view, &opps);
        plans.iter_mut().for_each(Plan::prepare);
        let nplans = plans.len();
        let nopp = opps.len();

        let hero = mask(&view.hole);
        let board = mask(&view.board);
        let to_come = 5 - view.board.len();
        let hero_strength = if board == 0 {
            preflop_strength(view.hole)
        } else {
            let cur = self.strength(board);
            let i = (0..N).find(|&i| co.mask[i] == hero).unwrap();
            self.cache[cur].eff[i]
        };
        let stands_reraise = hero_strength >= if board == 0 { 0.955 } else { 0.93 };
        let dead_money: f32 =
            (0..SEATS).filter(|&s| view.seats[s].dealt && view.seats[s].folded).map(|s| view.seats[s].total as f32).sum();
        let my_max = (me.total + me.stack) as f32;

        let in_position = !villains.iter().any(|&s| {
            let ord = |x: usize| (x + SEATS - view.button - 1) % SEATS;
            view.seats[s].stack > 0 && ord(s) > ord(view.seat)
        });
        let max_opp_stack = villains.iter().map(|&s| view.seats[s].stack).max().unwrap_or(0) as f32;
        let conf = opps.iter().map(|o| o.read.confidence).fold(1.0, f32::min);
        // Переводит накопленное в EV относительно фолда и выбирает ход.
        // Последнее значение: решение уже очевидно, дальше считать незачем.
        let judge = |acc: &[Acc], done: u32| {
            let n = done.max(1) as f64;
            let mut options: Vec<Option_> = Vec::with_capacity(nplans);
            for (p, a) in plans.iter().zip(acc) {
                let equity = if a.called > 0.0 { (a.share / a.called) as f32 } else { 1.0 };
                let avg_callers = plans_callers(p, nopp);
                let behind = (me.stack as f32 - p.cost).min(max_opp_stack).max(0.0);
                let pot_next = view.pot as f32 + p.cost * 2.0;
                let mut ev = a.ret / n - p.cost as f64;
                if to_come > 0 && behind > 0.0 && !p.all_in {
                    // Будущие улицы: сильная рука доберёт, слабая без позиции часто сдаст банк.
                    let depth = (behind / pot_next).min(1.0);
                    let fair = 1.0 / (1.0 + avg_callers.max(1.0));
                    let r = self.cfg.realize * (equity - fair)
                        + if in_position { self.cfg.position } else { -self.cfg.position };
                    ev += a.called_ret / n * (r * depth) as f64;
                }
                let mean = a.ret / n - p.cost as f64;
                let se = ((a.ret2 / n - mean * mean).max(0.0) / n).sqrt() as f32;
                let raise = matches!(p.action, Action::RaiseTo(_));
                options.push(Option_ {
                    action: p.action,
                    ev: ev as f32,
                    se,
                    equity,
                    fold_all: if raise { 1.0 - (a.called / n) as f32 } else { 0.0 },
                    bluff: raise && equity < 0.8 / (1.0 + avg_callers.max(1.0)),
                    all_in: p.all_in,
                });
            }

            // Выбор: блеф и ва-банк должны выигрывать с запасом, иначе берём спокойный ход.
            let margin = |o: &Option_, cost: f32| {
                if o.bluff || o.all_in {
                    self.cfg.z * o.se + self.cfg.margin * cost * (2.0 - conf)
                } else {
                    self.cfg.margin * 0.25 * cost
                }
            };
            let passive = options[0];
            let passive_ok = view.legal.can_check || passive.ev - margin(&passive, plans[0].cost) > 0.0;
            let mut best: Option<(Option_, f32)> = passive_ok.then_some((passive, passive.ev.max(0.0)));
            let floor = if passive_ok { passive.ev.max(0.0) } else { 0.0 };
            for (o, p) in options.iter().zip(&plans).skip(1) {
                let safe = o.ev - margin(o, p.cost);
                if safe > floor && safe > best.map_or(0.0, |b| b.1) {
                    best = Some((*o, safe));
                }
            }
            // Сравниваем выбранный ход со всеми остальными и с фолдом (ноль).
            let (value, se) = best.map_or((0.0, 0.0), |b| (b.1, b.0.se));
            let picked = best.map(|b| b.0.action);
            let beats = |other: f32, other_se: f32| value - other > self.cfg.sure * (se * se + other_se * other_se).sqrt();
            let clear = (picked.is_none() || view.legal.can_check || beats(0.0, 0.0))
                && options.iter().zip(&plans).all(|(o, p)| {
                    let safe = if o.action == passive.action && view.legal.can_check { o.ev } else { o.ev - margin(o, p.cost) };
                    picked == Some(o.action) || beats(safe, o.se)
                });
            (options, passive, best, clear)
        };

        let mut acc = [Acc::default(); 10];
        let mut done = 0u32;
        let mut score;
        let mut u = [0f32; SEATS];
        let mut q = [0f32; SEATS];
        'trial: for t in 0..self.cfg.trials {
            if t & 511 == 511 && t0.elapsed() > self.cfg.deadline {
                break;
            }
            if t > 0 && t % self.cfg.check == 0 && judge(&acc, done).3 {
                break;
            }
            let mut used = hero | board;
            let mut hand = [0u64; SEATS];
            for k in 0..nopp {
                let tb = &opps[k].range.table;
                let mut tries = 0;
                loop {
                    let c = tb[rng.below(tb.len() as u32) as usize] as usize;
                    if co.mask[c] & used == 0 {
                        used |= co.mask[c];
                        hand[k] = co.mask[c];
                        q[k] = opps[k].range.quantile[c];
                        break;
                    }
                    tries += 1;
                    if tries > 40 {
                        continue 'trial;
                    }
                }
            }
            let mut full = board;
            for _ in 0..to_come {
                loop {
                    let c = engine::Card(rng.below(52) as u8).bit();
                    if c & used == 0 {
                        used |= c;
                        full |= c;
                        break;
                    }
                }
            }
            // Руки оцениваем лениво: если все сбросили, вскрытия нет.
            let mut mine = u32::MAX;
            score = [u32::MAX; SEATS];
            for x in &mut u[..nopp] {
                *x = rng.f32();
            }
            done += 1;
            for (p, a) in plans.iter().zip(acc.iter_mut()) {
                // Кто остаётся и сколько вложит.
                let mut contrib = [0f32; SEATS];
                let mut calls = [false; SEATS];
                let mut top = 0f32; // самый большой вклад среди ответивших
                let mut ncall = 0;
                let mut reraised = false;
                for k in 0..nopp {
                    let f = p.fold[k];
                    let o = &opps[k];
                    // Сбрасывают прежде всего слабые руки; средняя частота фолда равна f.
                    let folds = f > 0.0 && u[k] >= ((q[k] - p.from[k]) * p.slope[k]).clamp(0.0, 1.0);
                    contrib[k] = o.total;
                    if !folds {
                        calls[k] = true;
                        ncall += 1;
                        contrib[k] = p.total.max(o.total).min(o.total + o.stack);
                        top = top.max(contrib[k]);
                        reraised |= q[k] > 1.0 - p.reraise[k];
                    }
                }
                let ret = if ncall == 0 {
                    // Все сбросили: забираем банк, наша лишняя ставка возвращается.
                    dead_money + contrib[..nopp].iter().sum::<f32>() + p.total
                } else {
                    let mut total = p.total;
                    if reraised {
                        if stands_reraise {
                            // Идём до конца: в среднем банк вырастает втрое.
                            total = (p.total * 3.0).min(my_max);
                            top = 0.0;
                            for k in 0..nopp {
                                if calls[k] {
                                    if q[k] > 1.0 - p.reraise[k] {
                                        contrib[k] = (contrib[k] * 3.0).min(opps[k].total + opps[k].stack);
                                    }
                                    top = top.max(contrib[k]);
                                }
                            }
                        } else {
                            // Рука не выдержит ререйза: возврат 0, цена вычтется в конце.
                            a.called += 1.0;
                            a.ret2 += (p.cost as f64).powi(2);
                            continue;
                        }
                    }
                    let extra = total - p.total;
                    let refund = (total - top).max(0.0);
                    let mine_in = total - refund;
                    // Слои банка выше вклада сильнейшего из победивших нас.
                    if mine == u32::MAX {
                        mine = evaluate_mask(hero | full);
                    }
                    let mut lost = 0f32;
                    let mut ties = 0;
                    for k in 0..nopp {
                        if calls[k] {
                            if score[k] == u32::MAX {
                                score[k] = evaluate_mask(hand[k] | full);
                            }
                            if score[k] > mine {
                                lost = lost.max(contrib[k]);
                            } else if score[k] == mine {
                                ties += 1;
                            }
                        }
                    }
                    let mut won = 0f32;
                    let mut pot = mine_in;
                    for c in &contrib[..nopp] {
                        won += c.min(mine_in) - c.min(lost.min(mine_in));
                        pot += c.min(mine_in);
                    }
                    won += mine_in - mine_in.min(lost);
                    pot += dead_money;
                    if lost == 0.0 {
                        won += dead_money;
                    }
                    let won = won / (1 + ties) as f32;
                    a.called += 1.0;
                    a.share += (won / pot) as f64;
                    a.called_ret += (won - extra) as f64;
                    won + refund - extra
                };
                let net = (ret - p.cost) as f64;
                a.ret += ret as f64;
                a.ret2 += net * net;
            }
        }

        let (mut options, passive, best, _) = judge(&acc, done);
        let pot_odds =
            (!view.legal.can_check).then(|| view.legal.call as f32 / (view.pot + view.legal.call) as f32);
        let chosen = best.map(|b| b.0);
        let focus = aggressor.map(|a| a.seat).filter(|s| villains.contains(s)).or_else(|| {
            // Без ставки: последний, кто вкладывался сам, иначе самый большой стек.
            view.actions
                .iter()
                .rev()
                .find(|a| a.paid > 0 && villains.contains(&a.seat))
                .map(|a| a.seat)
                .or_else(|| villains.iter().copied().max_by_key(|&s| view.seats[s].stack))
        });
        let reason = reason(view, chosen.as_ref(), &passive, pot_odds, bluff_prob, hero_strength, in_position);
        options.insert(
            0,
            Option_ { action: Action::Fold, ev: 0.0, se: 0.0, equity: 0.0, fold_all: 0.0, bluff: false, all_in: false },
        );
        Advice {
            action: chosen.map_or(Action::Fold, |c| c.action),
            win: passive.equity,
            pot_odds,
            ev: chosen.map_or(0.0, |c| c.ev),
            options,
            bluff_prob,
            reason,
            focus,
            trials: done,
            elapsed: t0.elapsed(),
        }
    }
}

fn plans_callers(p: &Plan, nopp: usize) -> f32 {
    p.fold[..nopp].iter().map(|f| 1.0 - f).sum()
}

fn pct(x: f32) -> String {
    format!("{:.0}%", x * 100.0)
}

fn reason(
    view: &PlayerView,
    chosen: Option<&Option_>,
    passive: &Option_,
    odds: Option<f32>,
    bluff: Option<f32>,
    strength: f32,
    in_position: bool,
) -> String {
    let win = pct(passive.equity);
    let draw = view.street > Street::Preflop
        && draw_bonus(mask(&view.hole), mask(&view.board), 5 - view.board.len()) >= 0.15;
    match (chosen, odds) {
        (None, Some(o)) if passive.equity >= o => {
            format!("Шанс {win} близок к цене {}, но руку трудно доиграть", pct(o))
        }
        (None, Some(o)) => format!("Шанс {win} ниже цены колла {}", pct(o)),
        (None, None) => "Продолжать невыгодно".into(),
        (Some(c), _) if c.bluff && draw => {
            format!("Полублеф с дро: все сбросят в {} случаев", pct(c.fold_all))
        }
        (Some(c), _) if c.bluff => format!("Блеф: все сбросят в {} случаев", pct(c.fold_all)),
        (Some(c), _) if matches!(c.action, Action::RaiseTo(_)) => {
            if view.street == Street::Preflop && strength < 0.8 && c.fold_all > 0.2 {
                format!(
                    "{}: блайнды сдадут в {} случаев",
                    if in_position { "Хорошая позиция" } else { "Рука играбельна" },
                    pct(c.fold_all)
                )
            } else if c.all_in {
                format!("Сильная рука: {} даже против тех, кто заплатит", pct(c.equity))
            } else {
                format!("Ставка на ценность: {} против тех, кто заплатит", pct(c.equity))
            }
        }
        (Some(_), Some(o)) => match bluff {
            Some(b) if b > 0.35 => format!("Соперник блефует в {} случаев, нужно {}", pct(b), pct(o)),
            _ if draw => format!("Дро: шанс {win} при цене {}", pct(o)),
            _ if passive.equity < o => {
                format!("Шанс {win} чуть ниже цены {}, но доберёте на следующих улицах", pct(o))
            }
            _ => format!("Шанс {win} выше цены колла {}", pct(o)),
        },
        (Some(_), None) => {
            if passive.equity > 0.55 {
                "Рука хорошая, но хуже редко заплатят: контроль банка".into()
            } else {
                format!("Шанс {win}: ставить невыгодно, смотрим бесплатно")
            }
        }
    }
}
