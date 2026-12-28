//! Одна раздача No-Limit Hold'em: блайнды, ставки, банки, вскрытие.

use crate::{cards::Card, eval::evaluate, rng::Rng, Chips, SEATS};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Street {
    Preflop,
    Flop,
    Turn,
    River,
}

impl Street {
    pub fn board_len(self) -> usize {
        match self {
            Street::Preflop => 0,
            Street::Flop => 3,
            Street::Turn => 4,
            Street::River => 5,
        }
    }
    pub fn next(self) -> Option<Street> {
        match self {
            Street::Preflop => Some(Street::Flop),
            Street::Flop => Some(Street::Turn),
            Street::Turn => Some(Street::River),
            Street::River => None,
        }
    }
    pub fn ru(self) -> &'static str {
        match self {
            Street::Preflop => "префлоп",
            Street::Flop => "флоп",
            Street::Turn => "тёрн",
            Street::River => "ривер",
        }
    }
}

/// `RaiseTo(x)` — поставить так, чтобы ставка на этой улице стала x (бет, рейз или ва-банк).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Action {
    Fold,
    Check,
    Call,
    RaiseTo(Chips),
}

/// Публичная запись о ходе. Всё, что видели бы люди за столом.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ActionRec {
    pub seat: usize,
    pub street: Street,
    pub action: Action,
    /// Сколько нужно было доставить до хода.
    pub to_call: Chips,
    /// Сколько фишек реально ушло в банк.
    pub paid: Chips,
    /// Весь банк до хода, вместе со ставками улицы.
    pub pot_before: Chips,
    /// Рейзов на улице до этого хода (на префлопе большой блайнд не считается).
    pub raises_before: u8,
    /// Соперников, которые ещё не сбросили.
    pub opponents: u8,
    pub all_in: bool,
}

impl ActionRec {
    pub fn is_raise(&self) -> bool {
        matches!(self.action, Action::RaiseTo(_))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum PublicEvent {
    HandStart { button: usize, sb: Chips, bb: Chips, dealt: [bool; SEATS] },
    Action(ActionRec),
    Board { street: Street, cards: Vec<Card> },
    /// Карты, открытые на вскрытии.
    Shown { seat: usize, cards: [Card; 2] },
    HandEnd { net: [Chips; SEATS] },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Legal {
    pub can_check: bool,
    /// Реальная цена колла (не больше стека).
    pub call: Chips,
    pub can_raise: bool,
    pub min_raise_to: Chips,
    /// Ва-банк.
    pub max_raise_to: Chips,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatView {
    pub dealt: bool,
    pub folded: bool,
    pub stack: Chips,
    /// Ставка на текущей улице.
    pub bet: Chips,
    /// Вложено за всю раздачу.
    pub total: Chips,
    /// Ещё должен ходить на этой улице, даже если никто не повысит.
    pub pending: bool,
}

impl SeatView {
    pub fn live(&self) -> bool {
        self.dealt && !self.folded
    }
}

/// Всё, что знает один игрок: свои карты и публичная информация.
#[derive(Clone, Debug)]
pub struct PlayerView {
    pub seat: usize,
    pub hole: [Card; 2],
    pub board: Vec<Card>,
    pub street: Street,
    pub button: usize,
    pub sb: Chips,
    pub bb: Chips,
    pub seats: [SeatView; SEATS],
    pub pot: Chips,
    pub current_bet: Chips,
    pub legal: Legal,
    pub actions: Vec<ActionRec>,
}

#[derive(Clone, Debug)]
pub struct HandConfig {
    pub stacks: [Chips; SEATS],
    pub button: usize,
    pub sb: Chips,
    pub bb: Chips,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pot {
    pub amount: Chips,
    pub eligible: Vec<usize>,
    /// Кто и сколько забрал (заполняется в конце раздачи).
    pub winners: Vec<(usize, Chips)>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HandResult {
    pub net: [Chips; SEATS],
    pub stacks: [Chips; SEATS],
    pub pots: Vec<Pot>,
    /// Неуравненная часть ставки, вернувшаяся игроку.
    pub refund: Option<(usize, Chips)>,
    pub showdown: bool,
}

#[derive(Clone, Debug)]
pub struct Hand {
    // Колода и карты приватны: наружу только через view() и result().
    board_cards: [Card; 5],
    holes: [[Card; 2]; SEATS],
    pub street: Street,
    button: usize,
    sb: Chips,
    bb: Chips,
    start: [Chips; SEATS],
    stack: [Chips; SEATS],
    bet: [Chips; SEATS],
    total: [Chips; SEATS],
    dealt: [bool; SEATS],
    folded: [bool; SEATS],
    need_act: [bool; SEATS],
    /// Уровень ставки сразу после последнего хода игрока на улице.
    acted_level: [Option<Chips>; SEATS],
    current_bet: Chips,
    /// Размер последнего полного повышения.
    last_raise: Chips,
    raises: u8,
    to_act: Option<usize>,
    actions: Vec<ActionRec>,
    events: Vec<PublicEvent>,
    result: Option<HandResult>,
}

/// Делит вложения на основной и побочные банки.
pub fn build_pots(total: &[Chips; SEATS], live: &[bool; SEATS]) -> Vec<Pot> {
    let mut levels: Vec<Chips> = (0..SEATS).filter(|&i| live[i] && total[i] > 0).map(|i| total[i]).collect();
    levels.sort_unstable();
    levels.dedup();
    let mut pots: Vec<Pot> = Vec::with_capacity(levels.len());
    let mut prev = 0;
    for &lv in &levels {
        let amount = total.iter().map(|&t| t.min(lv) - t.min(prev)).sum();
        let eligible = (0..SEATS).filter(|&i| live[i] && total[i] >= lv).collect();
        pots.push(Pot { amount, eligible, winners: vec![] });
        prev = lv;
    }
    // Деньги сбросивших сверх верхнего уровня остаются в последнем банке.
    let extra: Chips = total.iter().map(|&t| (t - prev).max(0)).sum();
    if let Some(last) = pots.last_mut() {
        last.amount += extra;
    }
    pots
}

impl Hand {
    pub fn new(cfg: &HandConfig, rng: &mut Rng) -> Hand {
        let mut deck = [Card(0); 52];
        for (i, c) in deck.iter_mut().enumerate() {
            *c = Card(i as u8);
        }
        // Нужны только первые 17 карт.
        for i in 0..17 {
            let j = i + rng.below(52 - i as u32) as usize;
            deck.swap(i, j);
        }
        Hand::with_deck(cfg, &deck)
    }

    /// Раздача из заданной колоды: место i получает карты 2i и 2i+1, борд — карты 12..17.
    pub fn with_deck(cfg: &HandConfig, deck: &[Card]) -> Hand {
        assert!(deck.len() >= 17);
        let dealt: [bool; SEATS] = std::array::from_fn(|i| cfg.stacks[i] > 0);
        assert!(dealt.iter().filter(|&&d| d).count() >= 2, "нужно минимум два игрока");
        assert!(dealt[cfg.button], "баттон на пустом месте");
        let mut h = Hand {
            board_cards: std::array::from_fn(|i| deck[12 + i]),
            holes: std::array::from_fn(|i| [deck[2 * i], deck[2 * i + 1]]),
            street: Street::Preflop,
            button: cfg.button,
            sb: cfg.sb,
            bb: cfg.bb,
            start: cfg.stacks,
            stack: cfg.stacks,
            bet: [0; SEATS],
            total: [0; SEATS],
            dealt,
            folded: [false; SEATS],
            need_act: dealt,
            acted_level: [None; SEATS],
            current_bet: cfg.bb,
            last_raise: cfg.bb,
            raises: 0,
            to_act: None,
            actions: Vec::with_capacity(24),
            events: Vec::with_capacity(32),
            result: None,
        };
        let (sb_seat, bb_seat) = h.blind_seats();
        h.put(sb_seat, cfg.sb);
        h.put(bb_seat, cfg.bb);
        h.events.push(PublicEvent::HandStart { button: cfg.button, sb: cfg.sb, bb: cfg.bb, dealt });
        h.advance(bb_seat);
        h
    }

    fn next_dealt(&self, from: usize) -> usize {
        (1..=SEATS).map(|k| (from + k) % SEATS).find(|&s| self.dealt[s]).unwrap()
    }

    pub fn blind_seats(&self) -> (usize, usize) {
        let n = self.dealt.iter().filter(|&&d| d).count();
        let sb = if n == 2 { self.button } else { self.next_dealt(self.button) };
        (sb, self.next_dealt(sb))
    }

    fn put(&mut self, seat: usize, amount: Chips) -> Chips {
        let a = amount.min(self.stack[seat]);
        self.stack[seat] -= a;
        self.bet[seat] += a;
        self.total[seat] += a;
        a
    }

    fn live(&self, s: usize) -> bool {
        self.dealt[s] && !self.folded[s]
    }

    fn others_with_chips(&self, seat: usize) -> bool {
        (0..SEATS).any(|s| s != seat && self.live(s) && self.stack[s] > 0)
    }

    fn to_call(&self, seat: usize) -> Chips {
        // Если большой блайнд неполный, платить больше, чем может ответить соперник, незачем.
        let reach = (0..SEATS)
            .filter(|&s| s != seat && self.live(s))
            .map(|s| self.bet[s] + self.stack[s])
            .max()
            .unwrap_or(0);
        (self.current_bet.min(reach) - self.bet[seat]).max(0)
    }

    pub fn pot(&self) -> Chips {
        self.total.iter().sum()
    }

    pub fn button(&self) -> usize {
        self.button
    }

    pub fn to_act(&self) -> Option<usize> {
        self.to_act
    }

    pub fn is_over(&self) -> bool {
        self.result.is_some()
    }

    pub fn result(&self) -> Option<&HandResult> {
        self.result.as_ref()
    }

    pub fn board(&self) -> &[Card] {
        &self.board_cards[..self.street.board_len()]
    }

    pub fn events(&self) -> &[PublicEvent] {
        &self.events
    }

    pub fn actions(&self) -> &[ActionRec] {
        &self.actions
    }

    /// Карты для повтора раздачи. До конца раздачи возвращает None.
    pub fn holes_after_end(&self) -> Option<[Option<[Card; 2]>; SEATS]> {
        self.result.as_ref()?;
        Some(std::array::from_fn(|i| self.dealt[i].then_some(self.holes[i])))
    }

    /// Весь борд для повтора. До конца раздачи возвращает None.
    pub fn full_board_after_end(&self) -> Option<[Card; 5]> {
        self.result.as_ref().map(|_| self.board_cards)
    }

    pub fn legal(&self, seat: usize) -> Legal {
        let to_call = self.to_call(seat);
        let max = self.bet[seat] + self.stack[seat];
        // Неполный ва-банк не открывает торговлю тому, кто уже ходил,
        // пока сумма повышений не дотянет до полного рейза.
        let reopened = match self.acted_level[seat] {
            None => true,
            Some(lv) => self.current_bet - lv >= self.last_raise,
        };
        let can_raise = reopened && max > self.current_bet && self.others_with_chips(seat);
        Legal {
            can_check: to_call == 0,
            call: to_call.min(self.stack[seat]),
            can_raise,
            min_raise_to: (self.current_bet + self.last_raise).min(max),
            max_raise_to: max,
        }
    }

    pub fn seats(&self) -> [SeatView; SEATS] {
        std::array::from_fn(|i| SeatView {
            dealt: self.dealt[i],
            folded: self.folded[i],
            stack: self.stack[i],
            bet: self.bet[i],
            total: self.total[i],
            pending: self.live(i) && self.stack[i] > 0 && self.need_act[i],
        })
    }

    pub fn view(&self, seat: usize) -> PlayerView {
        PlayerView {
            seat,
            hole: self.holes[seat],
            board: self.board().to_vec(),
            street: self.street,
            button: self.button,
            sb: self.sb,
            bb: self.bb,
            seats: self.seats(),
            pot: self.pot(),
            current_bet: self.current_bet,
            legal: self.legal(seat),
            actions: self.actions.clone(),
        }
    }

    /// Ход игрока, чья сейчас очередь.
    pub fn apply(&mut self, action: Action) -> Result<(), String> {
        let seat = self.to_act.ok_or("раздача окончена")?;
        let l = self.legal(seat);
        let to_call = self.to_call(seat);
        let mut rec = ActionRec {
            seat,
            street: self.street,
            action,
            to_call,
            paid: 0,
            pot_before: self.pot(),
            raises_before: self.raises,
            opponents: (0..SEATS).filter(|&s| s != seat && self.live(s)).count() as u8,
            all_in: false,
        };
        match action {
            Action::Fold => self.folded[seat] = true,
            Action::Check if l.can_check => {}
            Action::Check => return Err("чек невозможен, есть ставка".into()),
            Action::Call if !l.can_check => rec.paid = self.put(seat, l.call),
            Action::Call => return Err("нечего коллировать".into()),
            Action::RaiseTo(to) => {
                if !l.can_raise {
                    return Err("рейз запрещён: торговля не открыта заново".into());
                }
                if to > l.max_raise_to {
                    return Err("не хватает фишек".into());
                }
                if to < l.min_raise_to {
                    return Err(format!("минимальный рейз до {}", l.min_raise_to));
                }
                rec.paid = self.put(seat, to - self.bet[seat]);
                let inc = to - self.current_bet;
                if inc >= self.last_raise {
                    self.last_raise = inc;
                }
                self.current_bet = to;
                self.raises += 1;
                for s in 0..SEATS {
                    self.need_act[s] = self.live(s) && s != seat;
                }
            }
        }
        rec.all_in = rec.paid > 0 && self.stack[seat] == 0;
        self.need_act[seat] = false;
        self.acted_level[seat] = Some(self.current_bet);
        self.actions.push(rec);
        self.events.push(PublicEvent::Action(rec));
        self.advance(seat);
        Ok(())
    }

    fn advance(&mut self, from: usize) {
        if (0..SEATS).filter(|&s| self.live(s)).count() == 1 {
            return self.finish(false);
        }
        let mut from = from;
        loop {
            let next = (1..=SEATS).map(|k| (from + k) % SEATS).find(|&s| {
                self.live(s)
                    && self.stack[s] > 0
                    && self.need_act[s]
                    && (self.to_call(s) > 0 || self.others_with_chips(s))
            });
            if next.is_some() {
                self.to_act = next;
                return;
            }
            let Some(st) = self.street.next() else {
                return self.finish(true);
            };
            self.street = st;
            self.bet = [0; SEATS];
            self.acted_level = [None; SEATS];
            self.current_bet = 0;
            self.last_raise = self.bb;
            self.raises = 0;
            for s in 0..SEATS {
                self.need_act[s] = self.live(s);
            }
            self.events.push(PublicEvent::Board { street: st, cards: self.board().to_vec() });
            from = self.button;
        }
    }

    fn finish(&mut self, showdown: bool) {
        self.to_act = None;
        // Возврат неуравненной ставки.
        let mut order: Vec<usize> = (0..SEATS).collect();
        order.sort_by_key(|&s| -self.total[s]);
        let over = self.total[order[0]] - self.total[order[1]];
        let mut refund = None;
        if over > 0 {
            self.total[order[0]] -= over;
            self.stack[order[0]] += over;
            refund = Some((order[0], over));
        }
        let live: [bool; SEATS] = std::array::from_fn(|s| self.live(s));
        let mut pots = build_pots(&self.total, &live);
        let score: [u32; SEATS] = std::array::from_fn(|s| {
            if !showdown || !live[s] {
                return 0;
            }
            let mut c = self.board_cards.to_vec();
            c.extend(self.holes[s]);
            evaluate(&c)
        });
        for pot in &mut pots {
            let best = pot.eligible.iter().map(|&s| score[s]).max().unwrap();
            // Порядок слева от баттона: туда же уходят нечётные фишки.
            let winners: Vec<usize> = (1..=SEATS)
                .map(|k| (self.button + k) % SEATS)
                .filter(|s| pot.eligible.contains(s) && score[*s] == best)
                .collect();
            let n = winners.len() as Chips;
            for (i, &w) in winners.iter().enumerate() {
                let share = pot.amount / n + ((i as Chips) < pot.amount % n) as Chips;
                self.stack[w] += share;
                pot.winners.push((w, share));
            }
        }
        if showdown {
            for s in (0..SEATS).filter(|&s| live[s]) {
                self.events.push(PublicEvent::Shown { seat: s, cards: self.holes[s] });
            }
        }
        let net = std::array::from_fn(|s| self.stack[s] - self.start[s]);
        self.events.push(PublicEvent::HandEnd { net });
        self.result = Some(HandResult { net, stacks: self.stack, pots, refund, showdown });
    }
}
