use ai::{bot_decide, Brain, BrainConfig, Dossier, STYLES};
use engine::{Action::*, *};

fn deck(holes: &[&str], board: &str) -> Vec<Card> {
    let mut d: Vec<Card> = holes.iter().flat_map(|h| parse_cards(h)).collect();
    let b = parse_cards(board);
    let mut rest = (0..52).map(Card).filter(|c| !d.contains(c) && !b.contains(c)).collect::<Vec<_>>().into_iter();
    while d.len() < 12 {
        d.push(rest.next().unwrap());
    }
    d.extend(b);
    d
}

fn hand(n: usize, holes: &[&str], board: &str) -> Hand {
    let mut stacks = [0; SEATS];
    stacks[..n].fill(300_000);
    Hand::with_deck(&HandConfig { stacks, button: 0, sb: 1000, bb: 2000 }, &deck(holes, board))
}

fn play(h: &mut Hand, acts: &[Action]) {
    acts.iter().for_each(|&a| h.apply(a).unwrap());
}

fn brain() -> Brain {
    Brain::new(BrainConfig { trials: 8000, table: 8192, ..BrainConfig::table() })
}

#[test]
fn aces_heads_up_have_known_equity() {
    // Соперник ещё не ходил, его диапазон — почти любые две карты: эквити тузов около 85%.
    let h = hand(2, &["As Ad", "7c 2d"], "3h 8s Jd 4c 9h");
    let a = brain().advise(&h.view(0), &Dossier::default(), 1);
    assert!((0.80..0.88).contains(&a.win), "{}", a.win);
    assert!(matches!(a.action, RaiseTo(_)));
}

#[test]
fn folds_trash_and_plays_nuts() {
    // UTG-мусор против рейза: место 3 повышает, место 4 с 7-2 сбрасывает.
    let holes = ["Kh Qd", "9s 9d", "5c 6h", "As Ad", "7c 2d", "Jh 3s"];
    let mut h = hand(6, &holes, "Ah Ac Kd 4c 9h");
    play(&mut h, &[RaiseTo(6000)]);
    assert_eq!(brain().advise(&h.view(4), &Dossier::default(), 2).action, Fold);
    // Каре тузов на ривере: любая ставка соперника встречает рейз.
    play(&mut h, &[Fold, Fold, Fold, Fold, Call]);
    play(&mut h, &[Check, Check, Check, Check, RaiseTo(8000)]);
    let a = brain().advise(&h.view(3), &Dossier::default(), 3);
    assert!(matches!(a.action, RaiseTo(_)), "{a:?}");
    assert!(a.win > 0.99);
}

/// Главная проверка честности: меняем карты соперников и будущий борд, совет обязан совпасть до бита.
#[test]
fn advice_ignores_hidden_cards() {
    let a = hand(3, &["Ks Qs", "As Ad", "7c 2d"], "Kd 8s 3h Kh Kc");
    let b = hand(3, &["Ks Qs", "5c 4d", "Jh Jd"], "Kd 8s 3h 2s 9c");
    let mut res = vec![];
    for mut h in [a, b] {
        play(&mut h, &[RaiseTo(5000), Call, Call, Check, RaiseTo(9000)]);
        assert_eq!(h.to_act(), Some(0));
        let adv = brain().advise(&h.view(0), &Dossier::default(), 9);
        res.push((adv.action, adv.win.to_bits(), adv.ev.to_bits(), adv.bluff_prob.map(f32::to_bits)));
    }
    assert_eq!(res[0], res[1]);
}

/// Играем тысячи раздач: ход всегда допустим, а блеф и ва-банк берутся только с запасом по EV.
#[test]
fn risky_moves_need_a_margin() {
    let cfg = BrainConfig { trials: 300, ..BrainConfig::fast() };
    let (margin, z) = (cfg.margin, cfg.z);
    let mut brain = Brain::new(cfg);
    let mut dossier = Dossier::default();
    let mut rng = Rng::new(77);
    let mut risky = 0;
    for n in 0..6000 {
        let stacks = std::array::from_fn(|_| (5 + rng.below(200) as Chips) * 2000 + rng.below(1999) as Chips);
        let mut h = Hand::new(&HandConfig { stacks, button: n % 6, sb: 1000, bb: 2000 }, &mut rng);
        let mut seen = 0;
        loop {
            h.events()[seen..].iter().for_each(|e| dossier.observe(e));
            seen = h.events().len();
            let Some(seat) = h.to_act() else { break };
            let v = h.view(seat);
            let act = if seat == 0 {
                let a = brain.advise(&v, &dossier, rng.next_u64());
                let o = a.options.iter().find(|o| o.action == a.action).unwrap();
                assert!(o.ev.is_finite() && (0.0..=1.0001).contains(&a.win), "{a:?}");
                if (o.bluff || o.all_in) && !matches!(a.action, Check | Fold) {
                    risky += 1;
                    let cost = match a.action {
                        RaiseTo(to) => to - v.seats[0].bet,
                        _ => v.legal.call,
                    } as f32;
                    assert!(o.ev >= z * o.se + margin * cost * 0.99, "{o:?}");
                }
                a.action
            } else {
                bot_decide(&STYLES[seat - 1], &v, &dossier, &mut rng)
            };
            h.apply(act).unwrap();
        }
    }
    assert!(risky > 100, "{risky}");
}

#[test]
fn answers_faster_than_300_ms() {
    let mut brain = Brain::new(BrainConfig::table());
    let mut worst = std::time::Duration::ZERO;
    let mut h = hand(6, &["As Ks"], "Kd 8s 3h 2s 9c");
    for round in 0..4 {
        for _ in 0..3 {
            let t = std::time::Instant::now();
            let a = brain.advise(&h.view(h.to_act().unwrap()), &Dossier::default(), round);
            worst = worst.max(t.elapsed());
            assert!(a.trials > 1000);
        }
        let street = h.street;
        while !h.is_over() && h.street == street {
            let l = h.legal(h.to_act().unwrap());
            h.apply(if l.can_check { Check } else { Call }).unwrap();
        }
    }
    println!("худшее время ответа: {worst:?}");
    assert!(worst.as_millis() < 300, "{worst:?}");
}

#[test]
fn small_samples_are_not_trusted() {
    let base = Dossier::default().seats[1].read();
    let mut d = Dossier::default();
    let mut one_fold = |n: usize| {
        for _ in 0..n {
            let mut h = hand(3, &[], "3h 8s Jd 4c 9h");
            play(&mut h, &[RaiseTo(5000), Fold, Fold]);
            h.events().iter().for_each(|e| d.observe(e));
        }
        (d.seats[1].read(), d.seats[1].label(), d.seats[1].fold_pre[0].raw())
    };
    let (r, label, raw) = one_fold(2);
    assert_eq!(raw, Some(1.0));
    assert!((r.vpip - base.vpip).abs() < 0.04, "две раздачи почти не двигают оценку");
    assert!(r.fold_pre[0] < 0.70 && r.confidence < 0.1);
    assert_eq!(label, "мало данных");
    let (r, _, _) = one_fold(300);
    assert!(r.fold_pre[0] > 0.95 && r.vpip < 0.05 && r.confidence > 0.9);
}

#[test]
fn dossier_counts_actions() {
    let mut d = Dossier::default();
    // Место 0 рейз, 1 колл, 2 колл; на флопе 1 чек, 2 бет, 0 фолд, 1 колл; дальше чеки, на ривере бет 1 и колл 2.
    let mut h = hand(3, &["2c 7d", "5s 4s", "As Ad"], "Kd 8h 3h 9c Jc");
    play(&mut h, &[RaiseTo(5000), Call, Call, Check, RaiseTo(6000), Fold, Call]);
    play(&mut h, &[Check, Check, RaiseTo(20000), Call]);
    h.events().iter().for_each(|e| d.observe(e));
    let s = &d.seats;
    assert_eq!((s[0].vpip.k, s[0].pfr.k, s[1].vpip.k, s[1].pfr.k), (1.0, 1.0, 1.0, 0.0));
    assert_eq!(s[0].fold_rate(), Some(1.0));
    assert_eq!((s[1].aggr_post, s[1].calls_post), (1.0, 1.0));
    // Место 1 поставило ривер с пустой рукой и вскрылось: блеф засчитан.
    assert_eq!((s[1].bluff.n, s[1].bluff.k), (1.0, 1.0));
    assert_eq!(s.iter().map(|x| x.won).sum::<i64>(), 0);
}
