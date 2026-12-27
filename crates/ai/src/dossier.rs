//! Досье: что известно об игроках из открытых действий и вскрытий.

use crate::combos::made_percentile;
use engine::{Action, ActionRec, Card, PublicEvent, Street, SEATS};
use serde::{Deserialize, Serialize};

/// Счётчик «сделал k раз из n».
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Freq {
    pub n: f32,
    pub k: f32,
}

impl Freq {
    fn add(&mut self, hit: bool) {
        self.n += 1.0;
        self.k += hit as u8 as f32;
    }
    /// Оценка с усадкой: пока наблюдений мало, ответ близок к среднему игроку (`prior`).
    pub fn est(&self, prior: f32, weight: f32) -> f32 {
        (self.k + prior * weight) / (self.n + weight)
    }
    pub fn raw(&self) -> Option<f32> {
        (self.n > 0.0).then(|| self.k / self.n)
    }
}

/// Средний промах прогноза: копит (факт − прогноз) и отдаёт поправку с усадкой к нулю.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Miss {
    n: f32,
    sum: f32,
}

impl Miss {
    fn fix(&self, weight: f32) -> f32 {
        self.sum / (self.n + weight)
    }
    /// Учитывает промах и возвращает прогноз уже с поправкой, посчитанной ДО этого наблюдения.
    fn learn(&mut self, pred: f32, actual: f32, weight: f32) -> f32 {
        let fixed = pred + self.fix(weight);
        self.n += 1.0;
        self.sum += actual - pred;
        fixed
    }
}

/// Ситуация, в которой игрок отвечает на ставку.
#[derive(Clone, Copy, Debug)]
pub struct Facing {
    pub street: Street,
    /// Сколько рейзов сделано на улице, включая тот, на который он отвечает.
    pub raises: u8,
    /// Уже ходил на этой улице.
    pub acted: bool,
    /// Цена относительно банка до ставки.
    pub ratio: f32,
    /// Цена в больших блайндах.
    pub cost_bb: f32,
    /// Кто поставил.
    pub vs: usize,
    /// Сделал чек на этой улице.
    pub checked: bool,
    /// Сколько раз уже вкладывался после флопа.
    pub invested: u8,
}

/// Модель фолда одного игрока: базовые частоты и поправки, выученные на собственных промахах.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FoldModel {
    pre: [[Freq; 2]; 2],
    post: [Freq; 3],
    street: [[Miss; 2]; 4],
    cost: [[Miss; 5]; 2],
    vs: [[Miss; 2]; SEATS],
    /// Показанная сила: был ли чек и сколько раз уже платил.
    heat: [[Miss; 3]; 2],
}

const FOLD_W: f32 = 12.0;

fn logit_shift(p: f32, d: f32) -> f32 {
    let p = p.clamp(0.01, 0.99);
    1.0 / (1.0 + ((1.0 - p) / p * (-d).exp()))
}

impl FoldModel {
    fn base(&mut self, c: &Facing) -> (&mut Freq, f32, f32) {
        // На очень дорогие ставки в среднем падают чаще, даже если к банку они невелики.
        let dear = (0.35 * (c.cost_bb / 15.0).max(1.0).log2()).min(1.1);
        if c.street == Street::Preflop {
            let (lv, ac) = ((c.raises >= 2) as usize, c.acted as usize);
            let prior = [[0.62, 0.45], [0.82, 0.50]][lv][ac];
            (&mut self.pre[lv][ac], prior, (0.4 * (c.ratio / 0.6).ln()).clamp(-0.8, 1.0) + dear)
        } else {
            let b = size_bucket(c.ratio);
            let center = [0.33, 0.65, 1.1][b];
            (&mut self.post[b], PRIOR.fold_post[b], (0.4 * (c.ratio / center).ln()).clamp(-0.6, 0.8) + dear)
        }
    }

    fn cells(c: &Facing) -> ((usize, usize), (usize, usize), (usize, usize)) {
        let post = (c.street > Street::Preflop) as usize;
        let cost = [4.0, 10.0, 25.0, 60.0].iter().filter(|&&x| c.cost_bb >= x).count();
        ((c.street as usize, (c.raises >= 2) as usize), (post, cost), (c.vs, post))
    }

    fn heat(c: &Facing) -> (usize, usize) {
        (c.checked as usize, c.invested.min(2) as usize)
    }

    pub fn predict(&self, c: &Facing) -> f32 {
        let mut copy = *self;
        let (f, prior, shift) = copy.base(c);
        let p = logit_shift(f.est(prior, FOLD_W), shift);
        let (a, b, v) = Self::cells(c);
        let h = Self::heat(c);
        let p = if c.street > Street::Preflop { p + self.heat[h.0][h.1].fix(20.0) } else { p };
        let p = p + self.street[a.0][a.1].fix(20.0) + self.cost[b.0][b.1].fix(20.0) + self.vs[v.0][v.1].fix(20.0);
        p.clamp(0.02, 0.97)
    }

    fn learn(&mut self, c: &Facing, fold: bool) {
        let actual = fold as u8 as f32;
        let (f, prior, shift) = self.base(c);
        let p = logit_shift(f.est(prior, FOLD_W), shift);
        f.add(fold);
        let (a, b, v) = Self::cells(c);
        let h = Self::heat(c);
        let p = if c.street > Street::Preflop { self.heat[h.0][h.1].learn(p, actual, 20.0) } else { p };
        let p = self.street[a.0][a.1].learn(p, actual, 20.0);
        let p = self.cost[b.0][b.1].learn(p, actual, 20.0);
        self.vs[v.0][v.1].learn(p, actual, 20.0);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Stats {
    pub hands: u32,
    pub vpip: Freq,
    pub pfr: Freq,
    /// Повторный рейз против одного рейза.
    pub threebet: Freq,
    /// Фолд префлоп против первого рейза и против ререйза.
    pub fold_pre: [Freq; 2],
    /// Ставка постфлоп, когда можно было сделать чек.
    pub bet: Freq,
    /// Фолд постфлоп против маленькой, средней и крупной ставки.
    pub fold_post: [Freq; 3],
    /// Рейз постфлоп в ответ на ставку.
    pub raise_post: Freq,
    pub calls_post: f32,
    pub aggr_post: f32,
    /// Вскрытия после ставки или рейза на тёрне/ривере: сколько раз рука была слабой.
    pub bluff: Freq,
    pub won: i64,
    pub folds: FoldModel,
}

/// Оценки, которыми пользуется мозг. Уже с усадкой к среднему.
#[derive(Clone, Copy, Debug)]
pub struct Read {
    pub vpip: f32,
    pub pfr: f32,
    pub threebet: f32,
    pub fold_pre: [f32; 2],
    pub bet: f32,
    pub fold_post: [f32; 3],
    pub raise_post: f32,
    pub bluff: f32,
    /// 0 — ничего не знаем, 1 — статистике можно верить.
    pub confidence: f32,
}

/// Средний игрок: отправная точка, пока досье пустое.
const PRIOR: Read = Read {
    vpip: 0.32,
    pfr: 0.18,
    threebet: 0.08,
    fold_pre: [0.62, 0.50],
    bet: 0.42,
    fold_post: [0.32, 0.43, 0.52],
    raise_post: 0.12,
    bluff: 0.28,
    confidence: 0.0,
};

pub const MIN_HANDS: u32 = 30;

/// Размер ставки относительно банка до неё -> корзина.
pub fn size_bucket(ratio: f32) -> usize {
    if ratio < 0.45 {
        0
    } else if ratio < 0.85 {
        1
    } else {
        2
    }
}

/// Отношение ставки, на которую отвечает игрок, к банку до неё.
pub fn bet_ratio(to_call: i64, pot_before: i64) -> f32 {
    to_call as f32 / (pot_before - to_call).max(1) as f32
}

impl Stats {
    pub fn read(&self) -> Read {
        let p = PRIOR;
        // Общая склонность к фолду уточняет корзины, где данных ещё мало.
        let all = self.fold_post.iter().fold(Freq::default(), |a, f| Freq { n: a.n + f.n, k: a.k + f.k });
        let shift = all.est(p.fold_post[1], 12.0) - p.fold_post[1];
        Read {
            vpip: self.vpip.est(p.vpip, 20.0),
            pfr: self.pfr.est(p.pfr, 20.0),
            threebet: self.threebet.est(p.threebet, 25.0),
            fold_pre: [self.fold_pre[0].est(p.fold_pre[0], 12.0), self.fold_pre[1].est(p.fold_pre[1], 12.0)],
            bet: self.bet.est(p.bet, 15.0),
            fold_post: std::array::from_fn(|i| {
                self.fold_post[i].est((p.fold_post[i] + shift).clamp(0.05, 0.9), 12.0)
            }),
            raise_post: self.raise_post.est(p.raise_post, 20.0),
            bluff: self.bluff.est(p.bluff, 10.0),
            confidence: self.hands as f32 / (self.hands as f32 + MIN_HANDS as f32),
        }
    }

    /// Фактор агрессии: (беты + рейзы) / коллы постфлоп.
    pub fn aggression(&self) -> Option<f32> {
        (self.aggr_post + self.calls_post > 0.0).then(|| self.aggr_post / self.calls_post.max(1.0))
    }

    /// Как часто сбрасывает в ответ на любую ставку или рейз.
    pub fn fold_rate(&self) -> Option<f32> {
        let mut f = Freq::default();
        for x in self.fold_post.iter().chain(&self.fold_pre) {
            f.n += x.n;
            f.k += x.k;
        }
        f.raw()
    }

    pub fn reliable(&self) -> bool {
        self.hands >= MIN_HANDS
    }

    /// Вывод о стиле одним словом. Только по статистике.
    pub fn label(&self) -> &'static str {
        if !self.reliable() {
            return "мало данных";
        }
        let r = self.read();
        let af = self.aggression().unwrap_or(1.0);
        if r.vpip < 0.24 {
            "осторожный"
        } else if r.bluff > 0.38 && af > 1.5 {
            "часто блефует"
        } else if af < 0.8 {
            "коллер"
        } else if af > 1.8 {
            "агрессивный"
        } else {
            "без явного стиля"
        }
    }
}

/// Досье на весь стол. Место за столом = постоянный игрок.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Dossier {
    pub seats: [Stats; SEATS],
    #[serde(skip)]
    hand: HandMemo,
}

#[derive(Clone, Debug, Default)]
struct HandMemo {
    acted: [bool; SEATS],
    /// Ходил на текущей улице.
    acted_street: [bool; SEATS],
    bb: i64,
    /// Кто последним ставил или повышал на текущей улице.
    aggressor: Option<usize>,
    checked: [bool; SEATS],
    invested: [u8; SEATS],
    vpip: [bool; SEATS],
    pfr: [bool; SEATS],
    board: Vec<Card>,
    /// Ставил или повышал на тёрне/ривере.
    late_aggr: [bool; SEATS],
}

impl Dossier {
    pub fn observe(&mut self, ev: &PublicEvent) {
        match ev {
            PublicEvent::HandStart { dealt, bb, .. } => {
                self.hand.bb = *bb;
                self.hand.acted_street = [false; SEATS];
                self.hand.checked = [false; SEATS];
                self.hand.aggressor = None;
                self.hand.acted = [false; SEATS];
                self.hand.invested = [0; SEATS];
                self.hand.vpip = [false; SEATS];
                self.hand.pfr = [false; SEATS];
                self.hand.late_aggr = [false; SEATS];
                self.hand.board.clear();
                for i in 0..SEATS {
                    self.seats[i].hands += dealt[i] as u32;
                }
            }
            PublicEvent::Action(a) => self.action(a),
            PublicEvent::Board { cards, .. } => {
                self.hand.acted_street = [false; SEATS];
                self.hand.checked = [false; SEATS];
                self.hand.aggressor = None;
                self.hand.board.clear();
                self.hand.board.extend_from_slice(cards);
            }
            PublicEvent::Shown { seat, cards } => {
                if self.hand.late_aggr[*seat] && self.hand.board.len() == 5 {
                    let weak = made_percentile(*cards, &self.hand.board) < 0.55;
                    self.seats[*seat].bluff.add(weak);
                }
            }
            PublicEvent::HandEnd { net } => {
                for i in 0..SEATS {
                    self.seats[i].won += net[i];
                }
            }
        }
    }

    fn action(&mut self, a: &ActionRec) {
        let s = &mut self.seats[a.seat];
        let h = &mut self.hand;
        let raise = a.is_raise();
        let fold = a.action == Action::Fold;
        if let (Some(vs), true) = (h.aggressor, a.to_call > 0) {
            let c = Facing {
                street: a.street,
                raises: a.raises_before,
                acted: h.acted_street[a.seat],
                ratio: bet_ratio(a.to_call, a.pot_before),
                cost_bb: a.to_call as f32 / h.bb.max(1) as f32,
                vs,
                checked: h.checked[a.seat],
                invested: h.invested[a.seat],
            };
            s.folds.learn(&c, fold);
        }
        h.acted_street[a.seat] = true;
        h.checked[a.seat] |= a.action == Action::Check;
        h.invested[a.seat] += (a.street > Street::Preflop && a.paid > 0) as u8;
        if raise {
            h.aggressor = Some(a.seat);
        }
        if a.street == Street::Preflop {
            if !h.acted[a.seat] {
                h.acted[a.seat] = true;
                s.vpip.n += 1.0;
                s.pfr.n += 1.0;
            }
            if a.paid > 0 && !h.vpip[a.seat] {
                h.vpip[a.seat] = true;
                s.vpip.k += 1.0;
            }
            if raise && !h.pfr[a.seat] {
                h.pfr[a.seat] = true;
                s.pfr.k += 1.0;
            }
            if a.raises_before >= 1 && a.to_call > 0 {
                s.fold_pre[(a.raises_before >= 2) as usize].add(fold);
                if a.raises_before == 1 {
                    s.threebet.add(raise);
                }
            }
            return;
        }
        if a.to_call == 0 {
            s.bet.add(raise);
        } else {
            s.fold_post[size_bucket(bet_ratio(a.to_call, a.pot_before))].add(fold);
            s.raise_post.add(raise);
            s.calls_post += (a.action == Action::Call) as u8 as f32;
        }
        if raise {
            s.aggr_post += 1.0;
            if a.street >= Street::Turn {
                h.late_aggr[a.seat] = true;
            }
        }
    }
}
