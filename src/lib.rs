pub mod subtitles;
use unicode_normalization::UnicodeNormalization;
use std::collections::{BTreeMap, BTreeSet};

pub const LANGS: [&str; 4] = ["zh-TW", "ja", "ko", "th"];
#[derive(Debug, Default, Clone)]
pub struct Card {
    pub id: String,
    pub context: String,
    pub image: Option<String>,
    pub youtube: Option<String>,
    pub start: Option<u32>,
    pub end: Option<u32>,
    pub kind: String,
    pub stage: Option<String>,
    pub answers: BTreeMap<String, Vec<String>>,
}
#[derive(Debug, Clone)]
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
        } else if key == "image" {
            if card.image.is_some() || !value.split('/').all(|p| !p.is_empty() && p != "." && p != ".." && p.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))) { return Err(err("invalid image path")); }
            card.image = Some(value.into());
        } else if key == "youtube" {
            if card.youtube.is_some() || value.len()!=11 || !value.bytes().all(|b|b.is_ascii_alphanumeric() || b"-_".contains(&b)) {return Err(err("invalid YouTube ID"));}
            card.youtube=Some(value.into());
        } else if key == "start" || key == "end" {
            let time=value.parse::<u32>().map_err(|_|err("invalid video seconds"))?;
            let slot=if key=="start"{&mut card.start}else{&mut card.end};
            if slot.replace(time).is_some(){return Err(err("duplicate timestamp"));}
        } else if key == "stage" {
            if card.stage.is_some() || !["discovery","vocabulary","comprehension","transcription","production","review"].contains(&value){return Err(err("invalid pathway stage"));}
            card.stage=Some(value.into());
        } else if key == "kind" {
            if !card.kind.is_empty() || !["production", "dictation", "script", "video"].contains(&value) { return Err(err("invalid kind")); }
            card.kind = value.into();
        } else if LANGS.contains(&key) {
            if value.chars().any(|c| c.is_ascii_alphabetic()) { return Err(err("Latin letters forbidden in answers")); }
            card.answers.entry(key.into()).or_default().push(value.into());
        } else { return Err(err("unknown key")); }
    }
    if pack.cards.is_empty() { return Err("empty pack".into()); }
    for c in &mut pack.cards {
        if c.kind.is_empty() { c.kind = "production".into(); }
        if c.kind=="video" {if c.youtube.is_none() || c.end.unwrap_or(0)<=c.start.unwrap_or(0) || c.answers.len()!=1 {return Err(format!("{}: video requires ID, valid interval and one language",c.id));}} else if c.youtube.is_some() || c.start.is_some() || c.end.is_some(){return Err(format!("{}: video fields require kind video",c.id));}
        if (c.kind == "production" && c.context.is_empty() && c.image.is_none()) || c.context.chars().any(|x| x.is_ascii_alphabetic()) || c.answers.is_empty() {
            return Err(format!("{}: requires answers and visual context for production", c.id));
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
    variants.iter().any(|v| normalized(v).nfc().eq(normalized(answer).nfc()))
}
#[derive(Debug, Default)]
pub struct Score { pub spent: u32, pub mistakes: u32, used: BTreeSet<String> }
impl Score {
    pub fn hint(&mut self, key: &str, cost: u32) {
        if self.used.insert(key.into()) { self.spent = self.spent.saturating_add(cost); }
    }
    pub fn points(&self) -> u32 { 10u32.saturating_sub(self.spent.saturating_add(self.mistakes.saturating_mul(2))) }
}
pub fn progress_path() -> std::path::PathBuf {
    std::env::var_os("BABELFISH_PROGRESS").map(Into::into).unwrap_or_else(|| "progress.tsv".into())
}
pub fn record(pack: &str, card: &str, lang: &str, points: u32, score: &Score) -> std::io::Result<()> {
    use std::io::Write;
    let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs();
    let mut log = std::fs::OpenOptions::new().create(true).append(true).open(progress_path())?;
    writeln!(log, "{ts}\t{pack}\t{card}\t{lang}\t{points}\t{}\t{}", score.spent, score.mistakes)
}
pub fn speak(lang: &str, phrase: &str, speed: u32) -> std::io::Result<()> {
    let voice = if lang == "zh-TW" { "cmn" } else { lang };
    let status = std::process::Command::new("espeak-ng").args(["-v", voice, "-s", &speed.to_string(), "--", phrase]).status()?;
    if status.success() { Ok(()) } else { Err(std::io::Error::other(format!("espeak-ng: {status}"))) }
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
    #[test] fn single_language() { let p=parse("@babel 1\n@id script\n[a]\nkind: script\nja: あ").unwrap(); assert_eq!(p.cards[0].answers.len(),1); }
    #[test] fn video() {let p=parse("@babel 1\n@id v\n[a]\nkind: video\nyoutube: abcdefghijk\nstart: 2\nend: 5\nja: 水").unwrap();assert_eq!(p.cards[0].end,Some(5));assert!(parse("@babel 1\n@id v\n[a]\nkind: video\nyoutube: abcdefghijk\nstart: 5\nend: 2\nja: 水").is_err());}
    #[test] fn nfc() { assert!(matches("가", &["가".into()])); }
    #[test] fn answers() { assert!(matches(" ご飯。 ", &["ご飯".into()])); assert!(!matches("ごはん", &["ご飯".into()])); }
}
