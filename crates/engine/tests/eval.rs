use engine::eval::evaluate_mask;
use engine::*;

fn e(s: &str) -> u32 {
    evaluate(&parse_cards(s))
}
fn c(s: &str) -> Category {
    category(e(s))
}

#[test]
fn categories() {
    use Category::*;
    for (hand, want) in [
        ("As Ks Qs Js Ts 2d 3c", StraightFlush),
        ("As 2s 3s 4s 5s Kd Kc", StraightFlush),
        ("9c 9d 9h 9s Kd Kc Ks", Quads),
        ("9c 9d 9h Ks Kd 2c 3s", FullHouse),
        ("9c 9d 9h Ks Kd Kc 3s", FullHouse),
        ("As Js 9s 4s 2s Ad Ac", Flush),
        ("9c 8d 7h 6s 5d 5c 5s", Straight),
        ("Ac 2d 3h 4s 5d Kc Qs", Straight),
        ("Qc Kd Ah 2s 3d 4c 8s", HighCard),
        ("7c 7d 7h Ks Qd 2c 3s", Trips),
        ("7c 7d Kh Ks Qd Qc 3s", TwoPair),
        ("7c 7d Kh As Qd 2c 3s", Pair),
        ("7c 5d Kh As Qd 2c 3s", HighCard),
    ] {
        assert_eq!(c(hand), want, "{hand}");
    }
}

#[test]
fn kickers_and_order() {
    // кикер решает
    assert!(e("As Ad Kc 9h 7d 3s 2c") > e("Ah Ac Qc 9h 7d 3s 2c"));
    // шестая и седьмая карты не участвуют
    assert_eq!(e("As Ad Kc 9h 7d 3s 2c"), e("As Ad Kc 9h 7d 4s 2c"));
    // колесо — младший стрит
    assert!(e("Ac 2d 3h 4s 5d Kc Kd") < e("2c 3d 4h 5s 6d Kc Kd"));
    // из трёх пар берутся две старшие, кикер — лучший остаток
    assert_eq!(e("Ks Kd Qs Qd 2s 2d Ac"), e("Ks Kd Qs Qd 3s 4d Ac"));
    assert_eq!(e("Ks Kd Qs Qd 5s 5d 4c"), e("Ks Kd Qs Qd 5s 3d 4c"));
    // фулл: старшая тройка важнее пары
    assert!(e("3s 3d 3c 2s 2d 7h 8c") < e("4s 4d 4c 2s 2d 7h 8c"));
    // две тройки = фулл из старшей
    assert_eq!(e("9s 9d 9c 4s 4d 4c Ac"), e("9s 9d 9c 4s 4d Qc Ac"));
    // флеш бьёт стрит, фулл бьёт флеш
    assert!(e("As Js 9s 4s 2s 3d 5d") > e("9c 8d 7h 6s 5d Ac As"));
    // борд играет у обоих
    assert_eq!(e("As Kd Qh Js Tc 2c 3d"), e("As Kd Qh Js Tc 4h 4d"));
}

/// Известные частоты для всех C(52,5) рук.
#[test]
fn all_five_card_hands() {
    let mut n = [0u32; 9];
    let b: Vec<u64> = (0..52).map(|i| Card(i).bit()).collect();
    for i in 0..52 {
        for j in 0..i {
            for k in 0..j {
                for l in 0..k {
                    for m in 0..l {
                        n[(evaluate_mask(b[i] | b[j] | b[k] | b[l] | b[m]) >> 20) as usize] += 1;
                    }
                }
            }
        }
    }
    assert_eq!(n, [1302540, 1098240, 123552, 54912, 10200, 5108, 3744, 624, 40]);
}

/// Известные частоты для всех C(52,7) = 133 784 560 рук. На всех ядрах, пара секунд.
#[test]
fn all_seven_card_hands() {
    let b: Vec<u64> = (0..52).map(|i| Card(i).bit()).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(1, |x| x.get());
    let total = std::sync::Mutex::new([0u32; 9]);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                let mut n = [0u32; 9];
                loop {
                    let a = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if a >= 52 {
                        break;
                    }
                    for c in 0..a {
                        for d in 0..c {
                            for e in 0..d {
                                for f in 0..e {
                                    let m5 = b[a] | b[c] | b[d] | b[e] | b[f];
                                    for g in 0..f {
                                        let m6 = m5 | b[g];
                                        for bh in &b[..g] {
                                            n[(evaluate_mask(m6 | bh) >> 20) as usize] += 1;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                let mut t = total.lock().unwrap();
                for i in 0..9 {
                    t[i] += n[i];
                }
            });
        }
    });
    assert_eq!(
        *total.lock().unwrap(),
        [23294460, 58627800, 31433400, 6461620, 6180020, 4047644, 3473184, 224848, 41584]
    );
}
