pub mod subtitles;
use unicode_normalization::UnicodeNormalization;
use std::collections::{BTreeMap, BTreeSet};

pub const LANGS: [&str; 4] = ["zh-TW", "ja", "ko", "th"];
#[derive(Debug, Default, Clone)]
pub struct Card {
    pub id: String,
    pub context: String,
    pub image: Option<String>,
    pub image_brief: Option<String>,
    pub youtube: Option<String>,
    pub start: Option<u32>,
    pub end: Option<u32>,
    pub kind: String,
    pub stage: Option<String>,
    pub concept: Option<String>,
    pub skill: Option<String>,
    pub tiles: Vec<String>,
    pub strokes: Vec<Vec<(u16,u16)>>,
    pub answers: BTreeMap<String, Vec<String>>,
}
#[derive(Debug, Clone)]
pub struct Pack {
    pub id: String,
    pub title: Option<String>,
    pub cards: Vec<Card>,
}

pub const SKILLS: [&str;5]=["recognition","listening","writing","handwriting","context"];
impl Card {
    pub fn learning_skill(&self)->&str {
        self.skill.as_deref().unwrap_or(match self.kind.as_str(){
            "recognize"=>"recognition","dictation"=>"listening","trace"=>"handwriting","video"=>"context",_=>"writing"
        })
    }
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
    let mut pack = Pack { id: id.into(), title: None, cards: Vec::new() };
    let mut seen = BTreeSet::new();
    for (n, raw) in lines {
        let l = raw.trim();
        let err = |s: &str| format!("line {}: {}", n+1, s);
        if let Some(title)=l.strip_prefix("@title "){if !pack.cards.is_empty() || pack.title.is_some() || title.trim().is_empty() || title.chars().count()>160{return Err(err("invalid pack title"));}pack.title=Some(title.trim().into());continue;}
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
        } else if key == "image_brief" {
            if card.image_brief.is_some() || value.chars().count()>1000{return Err(err("invalid image brief"));}
            card.image_brief=Some(value.into());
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
         } else if key == "tile" {
            if value.chars().any(|c|c.is_ascii_alphabetic()||c.is_whitespace())||value.len()>48||card.tiles.len()>=24{return Err(err("invalid tile"));}
            card.tiles.push(value.into());
        } else if key == "stroke" {
            let points=value.split_whitespace().map(|p|{
                let (x,y)=p.split_once(',').ok_or_else(||err("expected x,y"))?;
                let x=x.parse::<u16>().map_err(|_|err("invalid x"))?;
                let y=y.parse::<u16>().map_err(|_|err("invalid y"))?;
                if x>1000||y>1000{return Err(err("coordinate outside 0..1000"))}Ok((x,y))
            }).collect::<Result<Vec<_>,String>>()?;
            if !(2..=128).contains(&points.len())||card.strokes.len()>=32{return Err(err("invalid stroke length or count"))}
            card.strokes.push(points);
        } else if key == "concept" {
            if card.concept.is_some() || !valid_id(value) || value.len()>160 {return Err(err("invalid concept id"));}
            card.concept=Some(value.into());
        } else if key == "skill" {
            if card.skill.is_some() || !["recognition","listening","writing","handwriting","context"].contains(&value){return Err(err("invalid skill"));}
            card.skill=Some(value.into());
        } else if key == "stage" {
            if card.stage.is_some() || !["discovery","vocabulary","comprehension","transcription","production","review"].contains(&value){return Err(err("invalid pathway stage"));}
            card.stage=Some(value.into());
        } else if key == "kind" {
            if !card.kind.is_empty() || !["production", "dictation", "script", "video", "trace", "compose", "recognize", "discovery"].contains(&value) { return Err(err("invalid kind")); }
            card.kind = value.into();
        } else if LANGS.contains(&key) {
            if value.chars().any(|c| c.is_ascii_alphabetic()) { return Err(err("Latin letters forbidden in answers")); }
            card.answers.entry(key.into()).or_default().push(value.into());
        } else { return Err(err("unknown key")); }
    }
    if pack.cards.is_empty() { return Err("empty pack".into()); }
    for c in &mut pack.cards {
        if c.kind.is_empty() { c.kind = "production".into(); }
        if c.kind=="video" {if c.youtube.is_none() || c.end.unwrap_or(0)<=c.start.unwrap_or(0) {return Err(format!("{}: video requires ID and valid interval",c.id));}} else if c.youtube.is_some() || c.start.is_some() || c.end.is_some(){return Err(format!("{}: video fields require kind video",c.id));}
        if ["trace","compose","recognize"].contains(&c.kind.as_str()) && c.answers.len()!=1{return Err(format!("{}: writing cards must be monolingual",c.id));}
        if c.kind=="trace" && (c.strokes.is_empty() || c.answers.values().any(|a|a.len()!=1)){return Err(format!("{}: trace needs a model and one answer",c.id));}
        if c.kind!="trace" && !c.strokes.is_empty(){return Err(format!("{}: strokes require trace",c.id));}
        if ["compose","recognize"].contains(&c.kind.as_str()) {if c.tiles.len()<2 || c.tiles.len()>24{return Err(format!("{}: requires 2–24 tiles",c.id));}let a=c.answers.values().next().unwrap();if !a.iter().any(|v| if c.kind=="recognize" {c.tiles.contains(v)} else {tile_possible(v,&c.tiles)}){return Err(format!("{}: tiles cannot form answer",c.id));}}else if !c.tiles.is_empty(){return Err(format!("{}: tiles require compose or recognize",c.id));}
        if c.image_brief.is_some() && c.image.is_none(){return Err(format!("{}: image brief requires an expected image path",c.id));}
        if (c.kind == "production" && c.context.is_empty() && c.image.is_none()) || c.context.chars().any(|x| x.is_ascii_alphabetic()) || c.answers.is_empty() {
            return Err(format!("{}: requires answers and visual context for production", c.id));
        }
    }
    Ok(pack)
}
fn tile_possible(answer:&str,tiles:&[String])->bool{
    // Bounded search, using each tile at most once.
    fn walk(s:&str,tiles:&[String],used:u32,budget:&mut usize)->bool{
        if s.is_empty(){return true}
        if *budget==0{return false}*budget-=1;
        for (i,t) in tiles.iter().enumerate(){if used&(1<<i)==0{if let Some(rest)=s.strip_prefix(t){if walk(rest,tiles,used|(1<<i),budget){return true}}}}
        false
    }
    walk(answer,tiles,0,&mut 100_000)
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
    #[test] fn concept_metadata(){let p=parse("@babel 1\n@id test\n[a]\nkind: dictation\nconcept: food.water\nko: 물\n[b]\nkind: script\nconcept: food.water\nskill: writing\nko: 물").unwrap();assert_eq!(p.cards[0].concept.as_deref(),Some("food.water"));assert_eq!(p.cards[0].learning_skill(),"listening");assert_eq!(p.cards[1].learning_skill(),"writing");assert!(parse("@babel 1\n@id test\n[a]\nkind: script\nskill: invalid\nko: 물").is_err());}
    #[test] fn pedagogical_paths(){for src in [include_str!("../packs/thai-syllables.babel"),include_str!("../packs/chinese-restaurant.babel"),include_str!("../packs/japanese-menu.babel"),include_str!("../packs/korean-numbers-context.babel")]{let p=parse(src).unwrap();assert_eq!(p.cards.len(),24);assert_eq!(p.cards.iter().filter(|c|c.kind=="discovery").count(),8);}}
    #[test] fn number_time_paths(){for (src,lang) in [(include_str!("../packs/thai-numbers.babel"),"th"),(include_str!("../packs/chinese-numbers.babel"),"zh-TW"),(include_str!("../packs/japanese-numbers.babel"),"ja"),(include_str!("../packs/korean-counting.babel"),"ko")]{let p=parse(src).unwrap();assert_eq!(p.cards.len(),48);assert_eq!(p.cards.iter().filter(|c|c.kind=="discovery").count(),16);assert!(p.cards.iter().all(|c|c.answers.len()==1&&c.answers.contains_key(lang)));}}
    #[test] fn starter() {
        let p = parse(include_str!("../packs/starter.babel")).unwrap();
        assert!(p.cards.len() >= 12);
    }
    #[test] fn bad_pack() { assert!(parse("@babel 2").is_err()); assert!(parse("@babel 1\n@id x\n[a]\ncontext: 🍎\nja: apple").is_err()); }
    #[test] fn score() { let mut s=Score::default(); s.hint("ko",3); s.hint("ko",3); s.mistakes=1; assert_eq!(s.points(),5); }
    #[test] fn single_language() { let p=parse("@babel 1\n@id script\n[a]\nkind: script\nja: あ").unwrap(); assert_eq!(p.cards[0].answers.len(),1); }
    #[test] fn video() {let p=parse("@babel 1\n@id v\n[a]\nkind: video\nyoutube: abcdefghijk\nstart: 2\nend: 5\nja: 水").unwrap();assert_eq!(p.cards[0].end,Some(5));assert!(parse("@babel 1\n@id v\n[a]\nkind: video\nyoutube: abcdefghijk\nstart: 5\nend: 2\nja: 水").is_err());}
    #[test] fn writing_cards(){assert!(parse("@babel 1\n@id a\n[x]\nkind: compose\ntile: か\ntile: な\nja: かな").is_ok());assert!(parse("@babel 1\n@id a\n[x]\nkind: compose\ntile: か\ntile: な\nja: かか").is_err());assert!(parse("@babel 1\n@id a\n[x]\nkind: trace\nstroke: 100,200 900,200\nzh-TW: 一").is_ok());}
    #[test] fn titled_multilingual_video(){let p=parse("@babel 1\n@id v\n@title Mon parcours\n[a]\nkind: video\nyoutube: abcdefghijk\nstart: 1\nend: 4\nja: 水\nko: 물").unwrap();assert_eq!(p.title.as_deref(),Some("Mon parcours"));assert_eq!(p.cards[0].answers.len(),2);}
    #[test] fn image_brief(){let p=parse("@babel 1\n@id media\n[a]\nkind: production\nimage: pending/media/a.png\nimage_brief: Un verre d’eau sur fond neutre\nzh-TW: 水").unwrap();assert!(p.cards[0].image_brief.is_some());assert!(parse("@babel 1\n@id media\n[a]\nimage_brief: verre\nzh-TW: 水").is_err());}
    #[test] fn nfc() { assert!(matches("가", &["가".into()])); }
    #[test] fn answers() { assert!(matches(" ご飯。 ", &["ご飯".into()])); assert!(!matches("ごはん", &["ご飯".into()])); }
}
