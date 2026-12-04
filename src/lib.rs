use std::collections::{BTreeMap, BTreeSet};

pub const LANGS: [&str; 4] = ["zh-TW", "ja", "ko", "th"];
#[derive(Debug, Default)]
pub struct Card {
    pub id: String,
    pub context: String,
    pub answers: BTreeMap<String, Vec<String>>,
}
#[derive(Debug)]
pub struct Pack {
    pub id: String,
    pub cards: Vec<Card>,
}

pub fn parse(input: &str) -> Result<Pack, String> {
    let mut lines = input.lines().enumerate().filter(|(_, l)| {
        let l = l.trim(); !l.is_empty() && !l.starts_with('#')
    });
    let (_, version) = lines.next().ok_or("empty pack")?;
    if version.trim() != "@babel 1" { return Err("expected @babel 1".into()); }
    let (_, id) = lines.next().ok_or("missing pack id")?;
    let id = id.trim().strip_prefix("@id ").ok_or("expected @id")?;
    if !valid_id(id) { return Err("invalid pack id".into()); }
    let mut pack = Pack { id: id.into(), cards: Vec::new() };
    let mut seen = BTreeSet::new();
    for (n, raw) in lines {
        let l = raw.trim();
        let err = |s: &str| format!("line {}: {}", n+1, s);
        if let Some(id) = l.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            if !valid_id(id) || !seen.insert(id.to_owned()) { return Err(err("invalid or duplicate card id")); }
            pack.cards.push(Card { id: id.into(), ..Card::default() });
            continue;
        }
        let card = pack.cards.last_mut().ok_or_else(|| err("expected card"))?;
        let (key, value) = l.split_once(':').ok_or_else(|| err("expected key: value"))?;
        let value = value.trim();
        if value.is_empty() { return Err(err("empty value")); }
        if key == "context" {
            if !card.context.is_empty() { return Err(err("duplicate context")); }
            card.context = value.into();
        } else if LANGS.contains(&key) {
            if value.chars().any(|c| c.is_ascii_alphabetic()) { return Err(err("Latin letters forbidden in answers")); }
            card.answers.entry(key.into()).or_default().push(value.into());
        } else { return Err(err("unknown key")); }
    }
    if pack.cards.is_empty() { return Err("empty pack".into()); }
    for c in &pack.cards {
        if c.context.is_empty() || c.context.chars().any(|x| x.is_ascii_alphabetic()) || c.answers.len() != 4 {
            return Err(format!("{}: requires visual context and four languages", c.id));
        }
    }
    Ok(pack)
}
fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
}
pub fn normalized(s: &str) -> &str {
    s.trim().trim_end_matches(['。','！','？','.','!','?']).trim_end()
}
pub fn matches(answer: &str, variants: &[String]) -> bool {
    variants.iter().any(|v| normalized(v) == normalized(answer))
}
#[derive(Debug, Default)]
pub struct Score { pub spent: u32, pub mistakes: u32, used: BTreeSet<String> }
impl Score {
    pub fn hint(&mut self, key: &str, cost: u32) {
        if self.used.insert(key.into()) { self.spent = self.spent.saturating_add(cost); }
    }
    pub fn points(&self) -> u32 { 10u32.saturating_sub(self.spent.saturating_add(self.mistakes.saturating_mul(2))) }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn starter() {
        let p = parse(include_str!("../packs/starter.babel")).unwrap();
        assert!(p.cards.len() >= 12);
    }
    #[test] fn bad_pack() { assert!(parse("@babel 2").is_err()); assert!(parse("@babel 1\n@id x\n[a]\ncontext: 🍎\nja: apple").is_err()); }
    #[test] fn score() { let mut s=Score::default(); s.hint("ko",3); s.hint("ko",3); s.mistakes=1; assert_eq!(s.points(),5); }
    #[test] fn answers() { assert!(matches(" ご飯。 ", &["ご飯".into()])); assert!(!matches("ごはん", &["ご飯".into()])); }
}
