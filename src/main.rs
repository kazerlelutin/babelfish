use babelfish::{parse, matches, Score, LANGS};
use std::{io::{self, Write}, fs::{self, OpenOptions}, path::PathBuf, process::Command, time::{SystemTime, UNIX_EPOCH}};
fn progress() -> PathBuf { std::env::var_os("BABELFISH_PROGRESS").map(PathBuf::from).unwrap_or_else(|| "progress.tsv".into()) }
fn main() {
    if let Err(e) = run() { eprintln!("{e}"); std::process::exit(1); }
}
fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.as_slice() == ["stats"] {
        let data = match fs::read_to_string(progress()) {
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
            for (i,c) in p.cards.iter().enumerate() {
                let answers=&c.answers[lang];
                let mut score=Score::default();
                println!("\n{} / {} · {} · {}\n/?",i+1,p.cards.len(),lang,c.context);
                let success=loop {
                    print!("> "); io::stdout().flush()?;
                    let mut line=String::new();
                    if io::stdin().read_line(&mut line)?==0 { return Ok(()); }
                    let a=line.trim();
                    match a {
                        "/quit"=>return Ok(()),
                        "/?"=>println!("/zh-TW /ja /ko /th (−3) | /1 (−2) | /audio (−1) | /skip | /quit"),
                        "/skip"=>{ println!("{}",answers[0]); break false; },
                        "/1"=>{ score.hint("first",2); println!("{}",answers[0].chars().next().unwrap()); },
                        "/audio"=>{
                            let voice=if lang=="zh-TW" {"cmn"} else {lang};
                            match Command::new("espeak-ng").args(["-v",voice,"--",answers[0].as_str()]).status() {
                                Ok(s) if s.success()=>score.hint("audio",1), _=>println!("🔇")
                            }
                        },
                        ""=>continue,
                        _ if a.starts_with('/')=>{
                            let other=&a[1..];
                            if other!=lang && LANGS.contains(&other) { score.hint(other,3); println!("{}",c.answers[other][0]); } else { println!("?"); }
                        },
                        _ if matches(a,answers)=>{ println!("✓ +{} XP",score.points()); break true; },
                        _=>{ score.mistakes=score.mistakes.saturating_add(1); println!("×"); }
                    }
                };
                let points=if success {score.points()} else {0}; total+=points;
                let ts=SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
                let mut log=OpenOptions::new().create(true).append(true).open(progress())?;
                writeln!(log,"{ts}\t{}\t{}\t{lang}\t{points}\t{}\t{}",p.id,c.id,score.spent,score.mistakes)?;
            }
            println!("Σ {total} XP");
        },
        _=>return Err("unknown command".into())
    }
    Ok(())
}
