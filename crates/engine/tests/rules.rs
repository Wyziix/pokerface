use engine::{Action::*, *};

/// Колода: карты мест 0..6 по две, затем борд. Недостающее добивается остатком колоды.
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

fn hand(stacks: &[Chips], button: usize, holes: &[&str], board: &str) -> Hand {
    let mut st = [0; SEATS];
    st[..stacks.len()].copy_from_slice(stacks);
    Hand::with_deck(&HandConfig { stacks: st, button, sb: 50, bb: 100 }, &deck(holes, board))
}

fn play(h: &mut Hand, acts: &[(usize, Action)]) {
    for &(seat, a) in acts {
        assert_eq!(h.to_act(), Some(seat), "ждали место {seat} перед {a:?}");
        h.apply(a).unwrap_or_else(|e| panic!("{seat} {a:?}: {e}"));
    }
}

const BOARD: &str = "2c 7d 9h Js 3c";

#[test]
fn blinds_and_order() {
    let mut h = hand(&[1000; 4], 0, &[], BOARD);
    assert_eq!(h.blind_seats(), (1, 2));
    play(&mut h, &[(3, Call), (0, Call), (1, Call), (2, Check)]);
    assert_eq!((h.street, h.pot(), h.to_act()), (Street::Flop, 400, Some(1)));
}

#[test]
fn heads_up_button_posts_small_blind_and_acts_first() {
    let mut h = hand(&[1000; 2], 0, &[], BOARD);
    assert_eq!(h.blind_seats(), (0, 1));
    play(&mut h, &[(0, Call), (1, Check), (1, Check), (0, Check)]);
    assert_eq!(h.street, Street::Turn);
}

#[test]
fn everyone_folds_to_big_blind() {
    let mut h = hand(&[1000; 3], 0, &[], BOARD);
    play(&mut h, &[(0, Fold), (1, Fold)]);
    let r = h.result().unwrap();
    assert_eq!(&r.net[..3], &[0, -50, 50]);
    assert_eq!(r.refund, Some((2, 50)));
    assert!(!r.showdown);
}

#[test]
fn min_raise_rules() {
    let mut h = hand(&[10_000; 4], 0, &[], BOARD);
    assert_eq!(h.legal(3).min_raise_to, 200);
    assert!(h.apply(RaiseTo(199)).is_err());
    play(&mut h, &[(3, RaiseTo(350))]); // повышение на 250
    assert_eq!(h.legal(0).min_raise_to, 600);
    assert!(h.apply(RaiseTo(599)).is_err());
    play(&mut h, &[(0, RaiseTo(1000))]); // на 650
    assert_eq!(h.legal(1).min_raise_to, 1650);
    play(&mut h, &[(1, Fold), (2, Fold), (3, Call)]);
    // новая улица: минимальный бет = большой блайнд
    assert_eq!(h.legal(3).min_raise_to, 100);
    assert!(h.apply(RaiseTo(99)).is_err());
    assert!(h.apply(Call).is_err());
    assert!(h.apply(RaiseTo(9001)).is_err());
}

#[test]
fn short_all_in_does_not_reopen_betting() {
    // Место 0 ставит 500, место 1 идёт ва-банк на 700 (неполный рейз), место 0 может только колл или фолд.
    let mut h = hand(&[5000, 700, 5000, 5000], 3, &[], BOARD);
    // баттон 3: SB=0, BB=1, первым ходит 2
    play(&mut h, &[(2, Fold), (3, Fold), (0, RaiseTo(500)), (1, RaiseTo(700))]);
    // больше соперников с фишками нет
    assert!(!h.legal(0).can_raise);

    let mut h = hand(&[5000, 5000, 700, 5000], 3, &[], BOARD);
    // SB=0, BB=1, UTG=2 (700), BTN=3
    play(&mut h, &[(2, Call), (3, RaiseTo(500)), (0, Call), (1, Call), (2, RaiseTo(700))]);
    let l = h.legal(3);
    assert!(!l.can_raise, "неполный ва-банк не открывает рейз");
    assert_eq!(l.call, 200);
    assert!(h.apply(RaiseTo(5000)).is_err());
    play(&mut h, &[(3, Call), (0, Call), (1, Call)]);
    assert_eq!(h.street, Street::Flop);
}

#[test]
fn short_all_in_keeps_raise_right_for_player_yet_to_act() {
    let mut h = hand(&[5000, 5000, 5000, 700], 1, &[], BOARD);
    // SB=2, BB=3 (700), UTG=0, BTN=1
    play(&mut h, &[(0, RaiseTo(500)), (1, Fold), (2, Call), (3, RaiseTo(700))]);
    assert!(!h.legal(0).can_raise);
    let mut h = hand(&[5000, 600, 5000, 5000], 3, &[], BOARD);
    // SB=0, BB=1 (600), UTG=2, BTN=3
    play(&mut h, &[(2, RaiseTo(400)), (3, Fold), (0, Fold), (1, RaiseTo(600))]);
    assert!(!h.legal(2).can_raise);
    let mut h = hand(&[600, 5000, 5000, 5000], 1, &[], BOARD);
    // SB=2, BB=3, UTG=0 (600), BTN=1: UTG ва-банк 600 — полный рейз
    play(&mut h, &[(0, RaiseTo(600)), (1, Call)]);
    assert_eq!(h.legal(2).min_raise_to, 1100);
    assert!(h.legal(2).can_raise);
}

#[test]
fn two_short_all_ins_that_add_up_reopen_betting() {
    // Бет 300, ва-банки 500 и 650: в сумме +350 >= 300, торговля открыта.
    let mut h = hand(&[10_000, 600, 750, 10_000], 3, &[], BOARD);
    // SB=0 BB=1 UTG=2 BTN=3
    play(&mut h, &[(2, Call), (3, Call), (0, Call), (1, Check)]);
    play(&mut h, &[(0, RaiseTo(300)), (1, RaiseTo(500)), (2, RaiseTo(650)), (3, Call)]);
    let l = h.legal(0);
    assert!(l.can_raise);
    assert_eq!(l.min_raise_to, 950);
}

#[test]
fn all_in_below_min_raise_is_allowed() {
    let mut h = hand(&[1000, 1000, 1000, 150], 0, &[], BOARD);
    let l = h.legal(3);
    assert!(l.can_raise);
    assert_eq!((l.min_raise_to, l.max_raise_to), (150, 150));
    play(&mut h, &[(3, RaiseTo(150))]);
    // минимальный рейз считается от последнего полного повышения
    assert_eq!(h.legal(0).min_raise_to, 250);
}

#[test]
fn side_pots_three_all_ins() {
    // 0: тузы (300), 1: короли (600), 2: дамы (1000)
    let mut h = hand(&[300, 600, 1000], 0, &["As Ad", "Ks Kd", "Qs Qd"], BOARD);
    play(&mut h, &[(0, RaiseTo(300)), (1, RaiseTo(600))]);
    // остальные уже ва-банк: рейзить некого, только колл
    assert!(!h.legal(2).can_raise);
    play(&mut h, &[(2, Call)]);
    let r = h.result().unwrap();
    assert_eq!(r.pots.len(), 2);
    assert_eq!((r.pots[0].amount, r.pots[0].eligible.clone()), (900, vec![0, 1, 2]));
    assert_eq!((r.pots[1].amount, r.pots[1].eligible.clone()), (600, vec![1, 2]));
    assert_eq!(r.refund, None);
    assert_eq!(&r.stacks[..3], &[900, 600, 400]);
}

#[test]
fn folded_money_stays_in_pots() {
    let mut h = hand(&[300, 2000, 2000, 2000], 3, &["As Ad", "Ks Kd", "Qs Qd", "5s 6s"], BOARD);
    // SB=0, BB=1, UTG=2, BTN=3
    play(&mut h, &[(2, RaiseTo(400)), (3, Call), (0, Call), (1, Call)]);
    assert_eq!(h.street, Street::Flop);
    play(&mut h, &[(1, RaiseTo(500)), (2, Call), (3, Fold)]);
    play(&mut h, &[(1, Check), (2, Check), (1, Check), (2, Check)]);
    let r = h.result().unwrap();
    // основной 300*4, побочный 100*3 + 500*2
    assert_eq!(r.pots.iter().map(|p| p.amount).collect::<Vec<_>>(), vec![1200, 1300]);
    assert_eq!(&r.stacks[..4], &[1200, 1100 + 1300, 1100, 1600]);
}

#[test]
fn split_pot_and_odd_chip() {
    // Борд — старший стрит, банк делят все.
    let b = "As Kd Qh Js Tc";
    let mut h = hand(&[1000; 3], 0, &["2c 3c", "4c 5c", "6c 7c"], b);
    play(&mut h, &[(0, Call), (1, Call), (2, Check)]);
    play(&mut h, &[(1, Check), (2, Check), (0, RaiseTo(101)), (1, Fold), (2, Call)]);
    play(&mut h, &[(2, Check), (0, Check), (2, Check), (0, Check)]);
    let r = h.result().unwrap();
    assert_eq!(r.pots[0].amount, 502);
    assert_eq!(&r.net[..3], &[50, -100, 50]);

    // Нечётная фишка уходит первому слева от баттона.
    let mut h = hand(&[1000; 3], 0, &["2c 3c", "4c 5c", "6c 7c"], b);
    play(&mut h, &[(0, RaiseTo(201)), (1, Fold), (2, Call)]);
    play(&mut h, &[(2, Check), (0, Check), (2, Check), (0, Check), (2, Check), (0, Check)]);
    let r = h.result().unwrap();
    assert_eq!(r.pots[0].amount, 452);
    assert_eq!(r.pots[0].winners, vec![(2, 226), (0, 226)]);
    let mut h = hand(&[1000; 4], 0, &["2c 3c", "4c 5c", "6c 7c", "8c 8d"], b);
    play(&mut h, &[(3, RaiseTo(201)), (0, Call), (1, Fold), (2, Call)]);
    for _ in 0..3 {
        play(&mut h, &[(2, Check), (3, Check), (0, Check)]);
    }
    // 653 на троих: 218 218 217
    assert_eq!(h.result().unwrap().pots[0].winners, vec![(2, 218), (3, 218), (0, 217)]);
}

#[test]
fn split_only_side_pot() {
    // Место 0 выигрывает основной банк, 1 и 2 делят побочный.
    let mut h = hand(&[200, 1000, 1000], 0, &["As Ad", "Ks Qd", "Kh Qc"], BOARD);
    play(&mut h, &[(0, RaiseTo(200)), (1, RaiseTo(1000)), (2, Call)]);
    let r = h.result().unwrap();
    assert_eq!(&r.stacks[..3], &[600, 800, 800]);
}

#[test]
fn short_big_blind_heads_up() {
    // Большой блайнд может поставить только 30: малому доплачивать нечего.
    let mut h = hand(&[1000, 30], 0, &["2h 4d", "As Ad"], BOARD);
    assert!(h.is_over());
    assert_eq!(&h.result().unwrap().stacks[..2], &[970, 60]);
    assert!(h.apply(Fold).is_err());
}

#[test]
fn short_big_blind_multiway_costs_full_blind() {
    let h = hand(&[1000, 1000, 30], 0, &[], BOARD);
    assert_eq!(h.legal(0).call, 100);
}

#[test]
fn hole_cards_hidden_until_end() {
    let mut h = hand(&[1000; 2], 0, &["As Ad", "Ks Kd"], BOARD);
    assert!(h.holes_after_end().is_none());
    let v = h.view(0);
    assert_eq!(v.hole.to_vec(), parse_cards("As Ad"));
    // В отладочном виде PlayerView нет карт соперника и будущего борда.
    let dump = format!("{v:?}");
    assert!(!dump.contains("Ks") && !dump.contains("Js"));
    play(&mut h, &[(0, Fold)]);
    assert!(h.holes_after_end().is_some());
    assert!(!h.events().iter().any(|e| matches!(e, PublicEvent::Shown { .. })));
}

/// Случайные раздачи: фишки сохраняются, раздача всегда заканчивается, стеки не уходят в минус.
#[test]
fn fuzz_chip_conservation() {
    let mut rng = Rng::new(7);
    let mut side = 0;
    for _ in 0..300_000 {
        let n = 2 + rng.below(5) as usize;
        let mut stacks = [0; SEATS];
        for s in stacks.iter_mut().take(n) {
            *s = 1 + rng.below(3000) as Chips;
        }
        rng.shuffle(&mut stacks);
        let button = (0..SEATS).cycle().skip(rng.below(6) as usize).find(|&i| stacks[i] > 0).unwrap();
        let mut h = Hand::new(&HandConfig { stacks, button, sb: 50, bb: 100 }, &mut rng);
        let mut steps = 0;
        while let Some(seat) = h.to_act() {
            let l = h.legal(seat);
            assert!(l.can_check == (l.call == 0));
            let a = match rng.below(10) {
                0 | 1 => Fold,
                2..=4 if l.can_raise => {
                    let span = (l.max_raise_to - l.min_raise_to) as u32;
                    RaiseTo(l.min_raise_to + rng.below(span / 3 + 1) as Chips)
                }
                5 if l.can_raise => RaiseTo(l.max_raise_to),
                _ if l.can_check => Check,
                _ => Call,
            };
            h.apply(a).unwrap();
            steps += 1;
            assert!(steps < 400);
        }
        let r = h.result().unwrap();
        assert_eq!(r.net.iter().sum::<Chips>(), 0);
        assert_eq!(r.stacks.iter().sum::<Chips>(), stacks.iter().sum::<Chips>());
        assert!(r.stacks.iter().all(|&s| s >= 0));
        side += (r.pots.len() > 1) as u32;
    }
    assert!(side > 10_000, "побочных банков мало: {side}");
}
