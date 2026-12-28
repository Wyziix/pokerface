//! Ход игры без графики: очередь ходов, паузы, режимы, запись истории.

use crate::{
    action_label,
    advisor::{self, Advisor, OverlayMsg, ToAdvisor},
    audit::{self, Job},
    store::{now, AdviceRec, HandRecord, Mode, Profile, SeatRec, Store},
};
use ai::{bot_decide, Advice, BrainConfig, Dossier, STYLES};
use engine::{rng::mix, Action, Chips, Hand, HandConfig, Rng, SEATS};
use std::{
    hash::{BuildHasher, Hasher},
    sync::mpsc::{Receiver, Sender},
    time::{Duration, Instant},
};

pub const HERO: usize = 0;
pub const START: Chips = 300_000;

pub struct TableDef {
    pub name: &'static str,
    pub sb: Chips,
    pub bb: Chips,
    /// Сколько фишек нужно, чтобы сесть.
    pub entry: Chips,
}

pub const TABLES: [TableDef; 3] = [
    TableDef { name: "Стол 1", sb: 1_000, bb: 2_000, entry: 0 },
    TableDef { name: "Стол 2", sb: 2_500, bb: 5_000, entry: 500_000 },
    TableDef { name: "Стол 3", sb: 5_000, bb: 10_000, entry: 1_000_000 },
];

pub fn bot_seed(hand: u64, index: usize) -> u64 {
    mix(&[hand, index as u64, 1])
}
pub fn ai_seed(hand: u64, index: usize) -> u64 {
    mix(&[hand, index as u64, 2])
}

fn fresh_seed() -> u64 {
    // RandomState берёт случайность у операционной системы.
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u64(now());
    h.finish()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speed {
    Calm,
    Fast,
    Max,
}

impl Speed {
    pub const ALL: [Speed; 3] = [Speed::Calm, Speed::Fast, Speed::Max];
    pub fn ru(self) -> &'static str {
        match self {
            Speed::Calm => "Обычно",
            Speed::Fast => "Быстро",
            Speed::Max => "Максимум",
        }
    }
    fn bot(self) -> Duration {
        Duration::from_millis([700, 180, 0][self as usize])
    }
    /// Пауза после новой карты борда.
    fn street(self) -> Duration {
        Duration::from_millis([600, 150, 0][self as usize])
    }
    fn between(self) -> Duration {
        Duration::from_millis([3500, 900, 0][self as usize])
    }
}

struct Pending {
    id: u64,
    advice: Option<Advice>,
    /// Я нажал кнопку раньше, чем пришёл совет.
    clicked: Option<Action>,
}

pub struct Game {
    pub mode: Mode,
    pub speed: Speed,
    /// Сдавать следующую раздачу без нажатия кнопки.
    pub auto_deal: bool,
    pub table: usize,
    pub stacks: [Chips; SEATS],
    pub hand: Option<Hand>,
    pub hands: u64,
    pub rebuys: u32,
    pub history: Vec<HandRecord>,
    /// Последнее сообщение для игрока (докупка, ошибка записи).
    pub notice: Option<String>,
    dossier: Dossier,
    before: Box<Dossier>,
    start: HandConfig,
    seed: u64,
    button: usize,
    seen: usize,
    ready_at: Instant,
    pending: Option<Pending>,
    advice_log: Vec<AdviceRec>,
    advisor: Advisor,
    audit_tx: Sender<Job>,
    audit_rx: Receiver<(u64, Chips)>,
    /// Раздачи, ждущие пересчёта за ИИ. Пишем на диск строго по порядку.
    waiting: std::collections::VecDeque<HandRecord>,
    done_audit: std::collections::HashSet<u64>,
    store: Store,
    turn_id: u64,
}

impl Game {
    pub fn new(
        store: Store,
        brain: BrainConfig,
        overlay: Sender<OverlayMsg>,
        wake: impl Fn() + Send + Clone + 'static,
    ) -> Game {
        let advisor = advisor::spawn(brain.clone(), overlay, wake.clone());
        let (audit_tx, audit_rx) = audit::spawn(brain, wake);
        let history = store.load_history();
        let p = store.load_profile();
        let dossier = p.as_ref().map(|p| p.dossier.clone()).unwrap_or_default();
        let _ = advisor.tx.send(ToAdvisor::Load(Box::new(dossier.clone())));
        let table = p.as_ref().map_or(0, |p| p.table.min(TABLES.len() - 1));
        let mut g = Game {
            mode: p.as_ref().map_or(Mode::Hints, |p| p.mode),
            speed: Speed::Calm,
            auto_deal: true,
            table,
            stacks: [0; SEATS],
            hand: None,
            hands: p.as_ref().map_or(0, |p| p.hands).max(history.last().map_or(0, |h| h.id)),
            rebuys: p.as_ref().map_or(0, |p| p.rebuys),
            history,
            notice: None,
            before: Box::new(dossier.clone()),
            dossier,
            start: HandConfig { stacks: [0; SEATS], button: 0, sb: 0, bb: 0 },
            seed: 0,
            button: SEATS - 1,
            seen: 0,
            ready_at: Instant::now(),
            pending: None,
            advice_log: vec![],
            advisor,
            audit_tx,
            audit_rx,
            waiting: Default::default(),
            done_audit: Default::default(),
            store,
            turn_id: 0,
        };
        g.stacks[HERO] = p.map_or(START, |p| p.stack);
        g.seat_bots();
        g
    }

    pub fn def(&self) -> &'static TableDef {
        &TABLES[self.table]
    }

    fn bot_stack(&self) -> Chips {
        self.def().bb * 150
    }

    fn seat_bots(&mut self) {
        let s = self.bot_stack();
        self.stacks[1..].fill(s);
    }

    pub fn in_hand(&self) -> bool {
        self.hand.as_ref().is_some_and(|h| !h.is_over())
    }

    pub fn can_sit(&self, table: usize) -> bool {
        self.stacks[HERO] >= TABLES[table].entry
    }

    /// Пересесть можно только между раздачами.
    pub fn sit(&mut self, table: usize) {
        if table != self.table && !self.in_hand() && self.can_sit(table) {
            self.table = table;
            self.hand = None;
            self.seat_bots();
            self.save();
        }
    }

    pub fn name(seat: usize) -> &'static str {
        if seat == HERO {
            "Вы"
        } else {
            STYLES[seat - 1].name
        }
    }

    pub fn dossier(&self) -> &Dossier {
        &self.dossier
    }

    pub fn deal(&mut self) {
        if self.in_hand() {
            return;
        }
        let bb = self.def().bb;
        self.notice = None;
        if self.stacks[HERO] < bb {
            // Остаток меньше блайнда: начинаем стек заново, на итог это не влияет.
            self.stacks[HERO] = START;
            self.rebuys += 1;
            if !self.can_sit(self.table) {
                self.table = 0;
                self.seat_bots();
            }
            self.notice = Some(format!("Стек кончился, выдано заново {}", crate::money(START)));
        }
        let bb = self.def().bb;
        for i in 1..SEATS {
            if self.stacks[i] < bb * 10 {
                self.stacks[i] = self.bot_stack();
            }
        }
        self.button = (self.button + 1) % SEATS;
        self.seed = fresh_seed();
        self.start = HandConfig { stacks: self.stacks, button: self.button, sb: self.def().sb, bb };
        self.before = Box::new(self.dossier.clone());
        self.hand = Some(Hand::new(&self.start, &mut Rng::new(self.seed)));
        self.hands += 1;
        self.seen = 0;
        self.advice_log.clear();
        self.pending = None;
        self.ready_at = Instant::now() + self.speed.bot();
        self.publish();
    }

    /// Рассылает новые события раздачи и, если мой ход, просит совет.
    fn publish(&mut self) {
        let Some(h) = &self.hand else { return };
        for e in &h.events()[self.seen..] {
            self.dossier.observe(e);
            let _ = self.advisor.tx.send(ToAdvisor::Event(e.clone()));
        }
        self.seen = h.events().len();
        if h.to_act() == Some(HERO) {
            self.turn_id += 1;
            self.pending = Some(Pending { id: self.turn_id, advice: None, clicked: None });
            let _ = self.advisor.tx.send(ToAdvisor::Turn {
                id: self.turn_id,
                seed: ai_seed(self.seed, h.actions().len()),
                view: Box::new(h.view(HERO)),
            });
        } else {
            let live = h.seats().map(|s| s.live());
            let _ = self.advisor.tx.send(ToAdvisor::Wait { pot: h.pot(), live });
        }
    }

    pub fn my_turn(&self) -> bool {
        self.mode != Mode::Auto && self.pending.as_ref().is_some_and(|p| p.clicked.is_none())
    }

    pub fn advice(&self) -> Option<&Advice> {
        self.pending.as_ref()?.advice.as_ref()
    }

    /// Моё нажатие кнопки.
    pub fn act(&mut self, a: Action) {
        if self.my_turn() {
            self.pending.as_mut().unwrap().clicked = Some(a);
            self.resolve();
        }
    }

    fn step(&mut self, a: Action) {
        let h = self.hand.as_mut().unwrap();
        let street = h.street;
        if let Err(e) = h.apply(a) {
            self.notice = Some(e);
            return;
        }
        let new_street = h.street != street;
        self.ready_at = Instant::now() + self.speed.bot() + if new_street { self.speed.street() } else { Duration::ZERO };
        self.publish();
        if self.hand.as_ref().unwrap().is_over() {
            self.finish();
        }
    }

    /// Применяет мой ход (или ход ИИ в авторежиме), когда совет уже посчитан и записан.
    fn resolve(&mut self) {
        let Some(p) = &self.pending else { return };
        let Some(adv) = &p.advice else { return };
        let taken = if self.mode == Mode::Auto {
            if Instant::now() < self.ready_at {
                return;
            }
            adv.action
        } else {
            match p.clicked {
                Some(a) => a,
                None => return,
            }
        };
        let h = self.hand.as_ref().unwrap();
        let legal = h.legal(HERO);
        self.advice_log.push(AdviceRec {
            index: h.actions().len(),
            advice: adv.action,
            label: action_label(adv.action, &legal),
            taken,
            followed: follows(taken, adv.action),
            win: adv.win,
            pot_odds: adv.pot_odds,
            ev_advice: adv.ev,
            ev_taken: closest_ev(adv, taken),
            bluff_prob: adv.bluff_prob,
            reason: adv.reason.clone(),
        });
        let undo = self.pending.take();
        let before = self.hand.as_ref().unwrap().actions().len();
        self.step(taken);
        if self.hand.as_ref().unwrap().actions().len() == before {
            // Недопустимый ход: возвращаем решение игроку.
            self.advice_log.pop();
            self.pending = undo.map(|p| Pending { clicked: None, ..p });
        }
    }

    fn finish(&mut self) {
        let h = self.hand.as_ref().unwrap();
        let r = h.result().unwrap().clone();
        self.stacks = r.stacks;
        let holes = h.holes_after_end().unwrap();
        let seats_view = h.seats();
        let def = self.def();
        let net = r.net[HERO];
        let rec = HandRecord {
            id: self.hands,
            time: now(),
            table: def.name.into(),
            mode: self.mode,
            sb: def.sb,
            bb: def.bb,
            button: self.button,
            seats: (0..SEATS)
                .map(|i| SeatRec {
                    name: Game::name(i).into(),
                    stack: self.start.stacks[i],
                    cards: holes[i],
                    shown: i == HERO || (r.showdown && seats_view[i].live()),
                })
                .collect(),
            board: h.full_board_after_end().unwrap(),
            board_seen: h.board().len(),
            actions: h.actions().to_vec(),
            advice: std::mem::take(&mut self.advice_log),
            result: r,
            my_net: net,
            ai_net: net,
        };
        if !rec.followed() {
            let _ = self.audit_tx.send(Job {
                id: rec.id,
                cfg: self.start.clone(),
                seed: self.seed,
                dossier: self.before.clone(),
            });
        }
        self.waiting.push_back(rec);
        self.flush();
        self.save();
        self.ready_at = Instant::now() + self.speed.between();
    }

    /// Переносит готовые раздачи в историю.
    fn flush(&mut self) {
        while let Ok((id, net)) = self.audit_rx.try_recv() {
            if let Some(r) = self.waiting.iter_mut().find(|r| r.id == id) {
                r.ai_net = net;
                self.done_audit.insert(id);
            }
        }
        while self.waiting.front().is_some_and(|r| r.followed() || self.done_audit.contains(&r.id)) {
            let r = self.waiting.pop_front().unwrap();
            self.done_audit.remove(&r.id);
            if let Err(e) = self.store.append(&r) {
                self.notice = Some(format!("История не записана: {e}"));
            }
            self.history.push(r);
        }
    }

    pub fn save(&mut self) {
        let p = Profile {
            stack: self.stacks[HERO],
            table: self.table,
            mode: self.mode,
            hands: self.hands,
            rebuys: self.rebuys,
            dossier: self.dossier.clone(),
        };
        if let Err(e) = self.store.save_profile(&p) {
            self.notice = Some(format!("Профиль не сохранён: {e}"));
        }
    }

    pub fn export(&self) -> Result<std::path::PathBuf, String> {
        self.store.export(&self.history)
    }

    /// Новая игра: 300 000, пустые досье и история. Старые файлы остаются в папке данных.
    pub fn reset(&mut self) {
        if let Err(e) = self.store.archive() {
            self.notice = Some(format!("Не удалось начать заново: {e}"));
            return;
        }
        self.dossier = Dossier::default();
        let _ = self.advisor.tx.send(ToAdvisor::Load(Box::default()));
        self.history.clear();
        self.waiting.clear();
        self.done_audit.clear();
        self.hand = None;
        self.pending = None;
        self.table = 0;
        self.hands = 0;
        self.rebuys = 0;
        self.stacks[HERO] = START;
        self.seat_bots();
        self.save();
    }

    /// Один шаг таймера. Возвращает, когда нужно вызвать снова (None = ждём игрока или поток).
    pub fn tick(&mut self) -> Option<Duration> {
        self.flush();
        // На максимальной скорости успеваем сделать несколько ходов за кадр.
        let frame = Instant::now();
        loop {
            while let Ok(r) = self.advisor.rx.try_recv() {
                if let Some(p) = self.pending.as_mut().filter(|p| p.id == r.id) {
                    p.advice = Some(r.advice);
                }
            }
            let wait = self.ready_at.saturating_duration_since(Instant::now());
            match self.hand.as_ref().map(|h| h.to_act()) {
                None => return None,
                Some(None) => {
                    if !self.auto_deal {
                        return None;
                    }
                    if !wait.is_zero() {
                        return Some(wait);
                    }
                    self.deal();
                }
                Some(Some(HERO)) => {
                    let moves = self.hand.as_ref().unwrap().actions().len();
                    self.resolve();
                    if self.hand.as_ref().unwrap().actions().len() == moves {
                        let auto = self.mode == Mode::Auto && self.advice().is_some();
                        return auto.then_some(wait.max(Duration::from_millis(1)));
                    }
                }
                Some(Some(seat)) => {
                    if !wait.is_zero() {
                        return Some(wait);
                    }
                    let h = self.hand.as_ref().unwrap();
                    let mut rng = Rng::new(bot_seed(self.seed, h.actions().len()));
                    let a = bot_decide(&STYLES[seat - 1], &h.view(seat), &self.dossier, &mut rng);
                    self.step(a);
                }
            }
            if frame.elapsed() > Duration::from_millis(8) {
                return Some(Duration::ZERO);
            }
        }
    }
}

/// Послушал ли я совет: то же действие, размер рейза в пределах четверти.
pub fn follows(taken: Action, advice: Action) -> bool {
    match (taken, advice) {
        (Action::RaiseTo(a), Action::RaiseTo(b)) => (a - b).abs() * 4 <= b,
        (a, b) => a == b,
    }
}

fn closest_ev(adv: &Advice, taken: Action) -> Option<f32> {
    match taken {
        Action::RaiseTo(x) => adv
            .options
            .iter()
            .filter_map(|o| match o.action {
                Action::RaiseTo(y) => Some(((x - y).abs(), o.ev)),
                _ => None,
            })
            .min_by_key(|p| p.0)
            .map(|p| p.1),
        a => adv.options.iter().find(|o| o.action == a).map(|o| o.ev),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ai::Brain;
    use std::sync::mpsc::channel;

    fn game(name: &str) -> (Game, Receiver<OverlayMsg>, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("pokerface_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (tx, rx) = channel();
        let mut g = Game::new(Store::new(dir.clone()), cfg(), tx, || {});
        g.speed = Speed::Max;
        (g, rx, dir)
    }

    fn cfg() -> BrainConfig {
        BrainConfig { trials: 400, ..BrainConfig::fast() }
    }

    fn total(g: &Game) -> usize {
        g.history.len() + g.waiting.len()
    }

    fn until(g: &mut Game, hands: usize, mut on_turn: impl FnMut(&mut Game)) {
        let t = Instant::now();
        g.deal();
        while total(g) < hands {
            g.tick();
            if g.my_turn() {
                on_turn(g);
            }
            assert!(t.elapsed().as_secs() < 120, "игра зависла");
            std::thread::yield_now();
        }
    }

    #[test]
    fn auto_mode_and_audit_agree() {
        let (mut g, overlay, dir) = game("auto");
        g.mode = Mode::Auto;
        g.auto_deal = false;
        let mut brain = Brain::new(cfg());
        for _ in 0..300 {
            let n = total(&g);
            until(&mut g, n + 1, |_| {});
            // Пересчёт раздачи обязан повторить живую игру ИИ до фишки.
            let job = Job { id: 0, cfg: g.start.clone(), seed: g.seed, dossier: g.before.clone() };
            let h = g.history.last().unwrap();
            assert_eq!(audit::replay_with_ai(&job, &mut brain), h.my_net, "раздача {}", h.id);
            assert_eq!(h.result.net.iter().sum::<Chips>(), 0);
        }
        assert!(g.history.iter().all(|h| h.followed() && h.ai_net == h.my_net));
        assert!(overlay.try_iter().any(|m| matches!(m, OverlayMsg::Advice { .. })));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn deviations_are_marked_audited_and_saved() {
        let (mut g, _o, dir) = game("dev");
        let mut rng = Rng::new(4);
        until(&mut g, 150, |g| {
            let l = g.hand.as_ref().unwrap().legal(HERO);
            let a = match rng.below(3) {
                0 if l.can_raise => Action::RaiseTo(l.min_raise_to),
                1 if !l.can_check => Action::Fold,
                _ if l.can_check => Action::Check,
                _ => Action::Call,
            };
            g.act(a);
        });
        g.auto_deal = false;
        let t = Instant::now();
        while !g.waiting.is_empty() && t.elapsed().as_secs() < 20 {
            g.flush();
        }
        let differ = g.history.iter().filter(|h| !h.followed()).count();
        assert!(differ > 20, "{differ}");
        assert!(g.history.iter().any(|h| h.ai_net != h.my_net));
        // порядок и сохранность на диске
        assert!(g.history.windows(2).all(|w| w[0].id + 1 == w[1].id));
        let back = Store::new(dir.clone()).load_history();
        let raw = std::fs::read_to_string(dir.join("history.jsonl")).unwrap();
        for l in raw.lines() {
            if let Err(e) = serde_json::from_str::<HandRecord>(l) {
                panic!("{e}: {l}");
            }
        }
        assert_eq!(back.len(), g.history.len());
        assert_eq!(back[3].my_net, g.history[3].my_net);
        let path = g.export().unwrap();
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(v["count"], g.history.len());
        // запись раздачи полностью восстанавливает её движком
        for r in &g.history {
            let h = r.replay(r.actions.len());
            assert_eq!(h.result().unwrap().net, r.result.net);
        }
        // профиль переживает перезапуск
        let p = Store::new(dir.clone()).load_profile().unwrap();
        // в памяти уже может идти следующая раздача
        assert_eq!(p.dossier.seats[2].hands as usize, g.history.len());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Долгая проверка: ИИ выигрывает и в самом приложении, а не только в симуляторе.
    /// `cargo test --release -p app --lib -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn app_itself_wins() {
        let results: Vec<(f64, usize)> = std::thread::scope(|s| {
            let jobs: Vec<_> = (0..24).collect::<Vec<_>>().chunks(6).map(|c| c.to_vec()).map(|games| {
                s.spawn(move || {
                    games.iter().map(|i| {
                        let dir = std::env::temp_dir().join(format!("pokerface_win{i}_{}", std::process::id()));
                        let (tx, _rx) = channel();
                        let cfg = BrainConfig { trials: 6_000, table: 8_192, ..BrainConfig::table() };
                        let mut g = Game::new(Store::new(dir.clone()), cfg, tx, || {});
                        g.speed = Speed::Max;
                        g.mode = Mode::Auto;
                        until(&mut g, 500, |_| {});
                        let bb: f64 = g.history.iter().map(|h| h.my_net as f64 / h.bb as f64).sum();
                        let _ = std::fs::remove_dir_all(dir);
                        (bb, g.history.len())
                    }).collect::<Vec<_>>()
                })
            }).collect();
            jobs.into_iter().flat_map(|j| j.join().unwrap()).collect()
        });
        let hands: usize = results.iter().map(|r| r.1).sum();
        let mean = results.iter().map(|r| r.0).sum::<f64>() / results.len() as f64;
        let sd = (results.iter().map(|r| (r.0 - mean).powi(2)).sum::<f64>() / (results.len() - 1) as f64).sqrt();
        let k = 100.0 / 500.0;
        let se = sd / (results.len() as f64).sqrt();
        println!("{hands} раздач: {:+.0} bb/100, 95% {:+.0} … {:+.0}", mean * k, (mean - 1.96 * se) * k, (mean + 1.96 * se) * k);
        assert!(mean > 0.0);
    }

    #[test]
    fn follow_rule() {
        assert!(follows(Action::RaiseTo(9000), Action::RaiseTo(10000)));
        assert!(!follows(Action::RaiseTo(5000), Action::RaiseTo(10000)));
        assert!(!follows(Action::Call, Action::RaiseTo(10000)));
        assert!(follows(Action::Fold, Action::Fold));
    }
}
