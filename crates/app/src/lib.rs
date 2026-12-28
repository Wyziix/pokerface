pub mod advisor;
pub mod audit;
pub mod game;
pub mod store;
pub mod ui;

use engine::{Action, Chips, Legal};

/// 1234567 -> "1 234 567" (неразрывные пробелы).
pub fn money(n: Chips) -> String {
    let s = n.unsigned_abs().to_string();
    let mut out = String::new();
    if n < 0 {
        out.push('−');
    }
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push('\u{a0}');
        }
        out.push(c);
    }
    out
}

pub fn signed(n: Chips) -> String {
    if n > 0 {
        format!("+{}", money(n))
    } else {
        money(n)
    }
}

/// Крупная подпись действия для оверлея.
pub fn action_label(a: Action, l: &Legal) -> String {
    match a {
        Action::Fold => "ФОЛД".into(),
        Action::Check => "ЧЕК".into(),
        Action::Call => format!("КОЛЛ {}", money(l.call)),
        Action::RaiseTo(x) if x == l.max_raise_to => "ВА-БАНК".into(),
        Action::RaiseTo(x) => format!("РЕЙЗ ДО {}", money(x)),
    }
}
