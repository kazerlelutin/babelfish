//! Import UTF-8 SRT and WebVTT into editable video exercises.
#[derive(Debug, PartialEq, Eq)]
pub struct Cue { pub start_ms:u64, pub end_ms:u64, pub text:String }
fn timestamp(s:&str)->Result<u64,String>{
    let s=s.replace(',',".");
    let (clock,ms)=s.split_once('.').ok_or("missing milliseconds")?;
    if ms.len()!=3 || !ms.bytes().all(|b|b.is_ascii_digit()){return Err("invalid milliseconds".into())}
    let parts:Vec<_>=clock.split(':').collect();
    if !(2..=3).contains(&parts.len()) || parts.iter().any(|p|p.is_empty()||!p.bytes().all(|b|b.is_ascii_digit())){return Err("invalid timestamp".into())}
    let seconds=parts[parts.len()-1].parse::<u64>().map_err(|_|"invalid seconds")?;
    let minutes=parts[parts.len()-2].parse::<u64>().map_err(|_|"invalid minutes")?;
    let hours=if parts.len()==3{parts[0].parse::<u64>().map_err(|_|"invalid hours")?}else{0};
    if seconds>=60||minutes>=60||hours>1000{return Err("timestamp out of range".into())}
    Ok((hours*3600+minutes*60+seconds)*1000+ms.parse::<u64>().map_err(|_|"invalid milliseconds")?)
}
pub fn parse(input:&str)->Result<Vec<Cue>,String>{
    if input.len()>512*1024{return Err("subtitle file too large".into())}
    let input=input.trim_start_matches('\u{feff}').replace("\r\n","\n").replace('\r',"\n");
    let mut cues=Vec::new();
    let mut block=Vec::new();
    for line in input.lines().chain(std::iter::once("")){
        if !line.trim().is_empty(){block.push(line.trim());continue}
        if block.is_empty(){continue}
        let first=block[0];
        if first=="WEBVTT"||first.starts_with("WEBVTT ")||first=="NOTE"||first.starts_with("NOTE ")||first=="STYLE"||first=="REGION"{block.clear();continue}
        let idx=if first.contains("-->"){0}else{1};
        let timing=block.get(idx).ok_or("missing cue timing")?;
        let (start,end)=timing.split_once("-->").ok_or("missing cue arrow")?;
        let start_ms=timestamp(start.trim())?;
        let end_ms=timestamp(end.split_whitespace().next().ok_or("missing end time")?)?;
        if end_ms<=start_ms{return Err("cue end must follow start".into())}
        let text=block[idx+1..].join(" ");
        if text.is_empty(){return Err("empty subtitle cue".into())}
        cues.push(Cue{start_ms,end_ms,text});
        if cues.len()>1000{return Err("more than 1000 cues".into())}
        block.clear();
    }
    if cues.is_empty(){return Err("no subtitle cues".into())}
    Ok(cues)
}
pub fn card_source(c:&Cue,video:&str,lang:&str)->Result<String,String>{
    if video.len()!=11||!video.bytes().all(|b|b.is_ascii_alphanumeric()||b"-_".contains(&b))||!crate::LANGS.contains(&lang){return Err("invalid video or language".into())}
    if c.text.contains(['<','>','\n','\r'])||c.text.chars().any(|x|x.is_ascii_alphabetic()) {return Err("remove markup, Latin text and speaker labels before import".into())}
    let start=c.start_ms/1000;let end=c.end_ms.div_ceil(1000);
    Ok(format!("[clip.{video}.{}.{}]\nkind: video\nstage: transcription\nyoutube: {video}\nstart: {start}\nend: {end}\n{lang}: {}\n",c.start_ms,c.end_ms,c.text))
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn srt(){let c=parse("\u{feff}1\r\n00:00:01,250 --> 00:00:03,010\r\n你好。\r\n\r\n").unwrap();assert_eq!(c[0].start_ms,1250);assert!(card_source(&c[0],"abcdefghijk","zh-TW").unwrap().contains("end: 4"));}
    #[test]fn vtt(){let c=parse("WEBVTT\n\nNOTE test\nignored\n\nx\n00:02.000 --> 00:04.500 align:start\n안녕하세요\n").unwrap();assert_eq!(c[0].end_ms,4500);}
    #[test]fn invalid(){assert!(parse("1\n00:01.000 --> 00:00.000\n水").is_err());assert!(card_source(&Cue{start_ms:0,end_ms:1000,text:"<b>水</b>".into()},"abcdefghijk","ja").is_err());}
}
