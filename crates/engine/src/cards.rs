use serde::{Deserialize, Serialize};
use std::fmt;

/// Карта 0..52: ранг * 4 + масть. Ранг 0 = двойка, 12 = туз. Масти: c d h s.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Card(pub u8);

const RANKS: &[u8; 13] = b"23456789TJQKA";
const SUITS: &[u8; 4] = b"cdhs";

pub fn card(rank: u8, suit: u8) -> Card {
    debug_assert!(rank < 13 && suit < 4);
    Card(rank * 4 + suit)
}

impl Card {
    #[inline]
    pub fn rank(self) -> u8 {
        self.0 >> 2
    }
    #[inline]
    pub fn suit(self) -> u8 {
        self.0 & 3
    }
    /// Бит карты в маске руки: по 16 бит на масть.
    #[inline]
    pub fn bit(self) -> u64 {
        1u64 << (self.suit() as u32 * 16 + self.rank() as u32)
    }
    pub fn rank_char(self) -> char {
        RANKS[self.rank() as usize] as char
    }
    pub fn parse(s: &str) -> Option<Card> {
        let b = s.as_bytes();
        if b.len() != 2 {
            return None;
        }
        let r = RANKS.iter().position(|&c| c == b[0].to_ascii_uppercase())?;
        let s = SUITS.iter().position(|&c| c == b[1].to_ascii_lowercase())?;
        Some(card(r as u8, s as u8))
    }
}

impl fmt::Display for Card {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.rank_char(), SUITS[self.suit() as usize] as char)
    }
}
impl fmt::Debug for Card {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl Serialize for Card {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}
impl<'de> Deserialize<'de> for Card {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Card::parse(&s).ok_or_else(|| serde::de::Error::custom(format!("плохая карта: {s}")))
    }
}

/// "As Kd 7c" -> карты. Паникует на мусоре: функция для тестов и констант.
pub fn parse_cards(s: &str) -> Vec<Card> {
    s.split_whitespace().map(|t| Card::parse(t).unwrap_or_else(|| panic!("плохая карта {t}"))).collect()
}

#[inline]
pub fn mask(cards: &[Card]) -> u64 {
    cards.iter().fold(0, |m, c| m | c.bit())
}
