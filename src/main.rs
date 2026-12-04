use babelfish::{parse, matches, Score, LANGS, record, speak, progress_path};
use unicode_segmentation::UnicodeSegmentation;
use std::{io::{self, Write}, fs};
fn main() {
    if let Err(e) = run() { eprintln!("{e}"); std::process::exit(1); }
}
fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.as_slice() == ["stats"] {
        let data = match fs::read_to_string(progress_path()) {
            Ok(s)=>s, Err(e) if e.kind()==io::ErrorKind::NotFound=>String::new(), Err(e)=>return Err(e.into())
        };
        for lang in LANGS {
            let mut n=0; let mut xp=0; let mut assisted=0;
            for l in data.lines() {
                let f: Vec<_>=l.split('\t').collect();
                if f.len()==7 && f[3]==lang { n+=1; xp+=f[4].parse::<u64>().unwrap_or(0); if f[5]!="0" { assisted+=1; } }
            }
            println!("{lang}: {n} | {xp} XP | ? {assisted}/{n}");
        }
        return Ok(());
    }
    if args.len()<2 { return Err("babelfish validate|inspect PACK / practice PACK LANG / stats".into()); }
    let p=parse(&fs::read_to_string(&args[1])?)?;
    match args[0].as_str() {
        "validate" => println!("✓ {} ({})",p.id,p.cards.len()),
        "inspect" => { println!("{}",p.id); for c in p.cards { println!("{} {}",c.id,c.context); } },
        "practice" => {
            let lang=args.get(2).ok_or("missing language")?.as_str();
            if !LANGS.contains(&lang) { return Err("zh-TW | ja | ko | th".into()); }
            let mut total=0;
            let cards: Vec<_> = p.cards.iter().filter(|c| c.answers.contains_key(lang)).collect();
            for (i,c) in cards.iter().enumerate() {
                let answers=&c.answers[lang];
                let mut score=Score::default();
                println!("\n{} / {} · {} · {}\n/?",i+1,cards.len(),lang,if c.kind == "production" { &c.context } else { "🔊" });
                let success=loop {
                    print!("> "); io::stdout().flush()?;
                    let mut line=String::new();
                    if io::stdin().read_line(&mut line)?==0 { return Ok(()); }
                    let a=line.trim();
                    match a {
                        "/quit"=>return Ok(()),
                        "/?"=>println!("/zh-TW /ja /ko /th (−3) | /1 (−2) | /audio (−1) | /skip | /quit"),
                        "/skip"=>{ println!("{}",answers[0]); break false; },
                        "/1"=>{ score.hint("first",2); println!("{}",answers[0].graphemes(true).next().unwrap()); },
                        "/audio"=>{
                            match speak(lang,&answers[0],160) {
                                Ok(())=>score.hint("audio",if c.kind=="production" {1} else {0}), Err(e)=>eprintln!("🔇 {e}")
                            }
                        },
                        ""=>continue,
                        _ if a.starts_with('/')=>{
                            let other=&a[1..];
                            if other!=lang && c.answers.contains_key(other) { score.hint(other,3); println!("{}",c.answers[other][0]); } else { println!("?"); }
                        },
                        _ if matches(a,answers)=>{ println!("✓ +{} XP",score.points()); break true; },
                        _=>{ score.mistakes=score.mistakes.saturating_add(1); println!("×"); }
                    }
                };
                let points=if success {score.points()} else {0}; total+=points;
                record(&p.id,&c.id,lang,points,&score)?;
            }
            println!("Σ {total} XP");
        },
        _=>return Err("unknown command".into())
    }
    Ok(())
}
