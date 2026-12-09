use super::*;
use axum::{body::Bytes, middleware::Next, extract::Request};
use std::path::{Path as FsPath,PathBuf};

fn authorize(a:&App,h:&HeaderMap)->Result<(),ErrCode>{
    let mut auth=a.auth.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;
    session(a,&mut auth,h)?; Ok(())
}
pub async fn studio_origin(req:Request,next:Next)->Response{
    // Reject cross-site browser writes, including multipart uploads.
    if req.method()!=axum::http::Method::GET && req.method()!=axum::http::Method::HEAD {
        if req.headers().get("sec-fetch-site").and_then(|v|v.to_str().ok()).is_some_and(|s|s!="same-origin" && s!="none"){
            return StatusCode::FORBIDDEN.into_response();
        }
        if let Some(origin)=req.headers().get(header::ORIGIN).and_then(|v|v.to_str().ok()){
            let host=req.headers().get(header::HOST).and_then(|v|v.to_str().ok()).unwrap_or("");
            if host.is_empty() || (origin!=format!("https://{host}") && origin!=format!("http://{host}")){return StatusCode::FORBIDDEN.into_response();}
        }
    }
    next.run(req).await
}
fn root()->PathBuf{PathBuf::from("/data/packs")}
fn safe_id(id:&str)->bool{!id.is_empty()&&id.len()<=100&&id.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b))&&id!="."&&id!=".."}
fn sources()->Result<Vec<(PathBuf,String,Pack)>,ErrCode>{
    let mut out=Vec::new();
    for entry in std::fs::read_dir(root()).map_err(internal)?{
        let entry=entry.map_err(internal)?;
        if entry.path().extension().and_then(|x|x.to_str())!=Some("babel")||!entry.file_type().map_err(internal)?.is_file(){continue;}
        let text=std::fs::read_to_string(entry.path()).map_err(internal)?;
        let pack=babelfish::parse(&text).map_err(internal)?;
        out.push((entry.path(),text,pack));
    }
    out.sort_by(|a,b|a.2.id.cmp(&b.2.id));Ok(out)
}
pub async fn studio_list(State(a):State<Shared>,h:HeaderMap)->Api{
    authorize(&a,&h)?;
    Ok(Json(json!({"packs":sources()?.iter().map(|(_,_,p)|json!({"id":p.id,"title":p.title,"cards":p.cards.len()})).collect::<Vec<_>>()})))
}
pub async fn studio_source(State(a):State<Shared>,h:HeaderMap,Path(id):Path<String>)->Api{
    authorize(&a,&h)?;
    let (_,source,_)=sources()?.into_iter().find(|(_,_,p)|p.id==id).ok_or(StatusCode::NOT_FOUND)?;
    Ok(Json(json!({"revision":digest(&source),"source":source})))
}
#[derive(Deserialize)] pub struct Draft{source:String,original:Option<String>,revision:Option<String>}
fn inspect(source:&str)->Result<Pack,String>{
    if source.len()>512*1024{return Err("Pack trop volumineux (512 Kio maximum).".into())}
    let pack=babelfish::parse(source)?;
    if !safe_id(&pack.id)||pack.cards.len()>1000{return Err("Identifiant invalide ou plus de 1000 cartes.".into())}
    Ok(pack)
}
fn diagnostics(pack:&Pack)->Vec<String>{
    let mut warnings=Vec::new();
    for c in &pack.cards{
        if let Some(name)=&c.image{
            if shared_svg(name).is_none()&&!root().join(name).is_file(){warnings.push(format!("{} : image absente ({})",c.id,name));}
        }
        
    }
    let count=pack.cards.iter().filter(|c|c.kind=="video").count();if count>0{warnings.push(format!("{count} extraits vidéo : vérifier les temps et les transcriptions."));}
    warnings
}
pub async fn studio_validate(State(a):State<Shared>,h:HeaderMap,Json(v):Json<Draft>)->Api{
    authorize(&a,&h)?;
    Ok(Json(match inspect(&v.source){
        Ok(p)=>json!({"valid":true,"id":p.id,"title":p.title,"warnings":diagnostics(&p),"cards":p.cards.iter().map(|c|json!({"id":c.id,"kind":c.kind,"stage":c.stage,"concept":c.concept,"skill":c.skill,"tiles":c.tiles,"strokes":c.strokes,"context":c.context,"image":c.image,"image_brief":c.image_brief,"image_missing":c.image.as_ref().is_some_and(|name|shared_svg(name).is_none()&&!root().join(name).is_file()),"youtube":c.youtube,"start":c.start,"end":c.end,"answers":c.answers})).collect::<Vec<_>>()}),
        Err(e)=>json!({"valid":false,"error":e})
    }))
}
fn atomic_write(path:&FsPath,bytes:&[u8])->Result<(),ErrCode>{
    let tmp=path.with_extension(format!("{}.tmp",token()));
    let result=(||->std::io::Result<()>{
        use std::io::Write;
        let mut f=std::fs::OpenOptions::new().create_new(true).write(true).open(&tmp)?;
        f.write_all(bytes)?;f.sync_all()?;std::fs::rename(&tmp,path)?;
        if let Some(parent)=path.parent(){std::fs::File::open(parent)?.sync_all()?;}Ok(())
    })();
    if result.is_err(){let _=std::fs::remove_file(tmp);}
    result.map_err(internal)
}
pub async fn studio_save(State(a):State<Shared>,h:HeaderMap,Json(v):Json<Draft>)->Api{
    let mut auth=a.auth.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;
    session(&a,&mut auth,&h)?;
    let pack=match inspect(&v.source){Ok(p)=>p,Err(e)=>return Ok(Json(json!({"valid":false,"error":e})))};
    let mut catalog=a.packs.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;
    let existing=sources()?;
    let path=if let Some(id)=v.original{
        if id!=pack.id{return Ok(Json(json!({"valid":false,"error":"Identifiant du pack immuable : créer une copie pour le modifier."})))}
        let (path,old,_)=existing.iter().find(|(_,_,p)|p.id==id).ok_or(StatusCode::NOT_FOUND)?;
        if v.revision.as_deref()!=Some(digest(old).as_str()){return Err(StatusCode::CONFLICT)}
        path.clone()
    }else{
        if existing.iter().any(|(_,_,p)|p.id==pack.id){return Err(StatusCode::CONFLICT)}
        let path=root().join(format!("{}.babel",pack.id));
        if path.exists(){return Err(StatusCode::CONFLICT)}path
    };
    atomic_write(&path,v.source.as_bytes())?;
    if let Some(i)=catalog.iter().position(|p|p.id==pack.id){catalog[i]=pack;for s in auth.sessions.values_mut(){if s.exercise.as_ref().is_some_and(|e|e.pack==i){s.exercise=None;}}}
    else{catalog.push(pack);}
    Ok(Json(json!({"valid":true,"revision":digest(&v.source)})))
}
#[derive(Deserialize)]pub struct PreviewQuery{path:String}
pub async fn studio_preview(State(a):State<Shared>,h:HeaderMap,axum::extract::Query(q):axum::extract::Query<PreviewQuery>)->Result<Response,ErrCode>{
    authorize(&a,&h)?;
    if let Some(svg)=shared_svg(&q.path){return Ok(([(header::CONTENT_TYPE,"image/svg+xml"),(header::CACHE_CONTROL,"private, no-store")],svg).into_response());}
    let base=std::fs::canonicalize(root()).map_err(internal)?;
    let path=std::fs::canonicalize(base.join(q.path)).map_err(|_|StatusCode::NOT_FOUND)?;
    if !path.starts_with(&base){return Err(StatusCode::FORBIDDEN)}
    let mime=match path.extension().and_then(|s|s.to_str()){Some("png")=>"image/png",Some("jpg"|"jpeg")=>"image/jpeg",Some("webp")=>"image/webp",_=>return Err(StatusCode::UNSUPPORTED_MEDIA_TYPE)};
    let bytes=tokio::fs::read(path).await.map_err(internal)?;
    Ok(([(header::CONTENT_TYPE,mime),(header::CACHE_CONTROL,"private, no-store")],bytes).into_response())
}
pub async fn studio_media(State(a):State<Shared>,h:HeaderMap,Path(ext):Path<String>,body:Bytes)->Api{
    authorize(&a,&h)?;
    if body.is_empty()||body.len()>2*1024*1024{return Err(StatusCode::PAYLOAD_TOO_LARGE)}
    let valid=match ext.as_str(){
        "png"=>body.starts_with(b"\x89PNG\r\n\x1a\n"),
        "jpg"=>body.starts_with(&[0xff,0xd8,0xff]),
        "webp"=>body.starts_with(b"RIFF")&&body.get(8..12)==Some(&b"WEBP"[..]),
        _=>false
    };
    if !valid{return Err(StatusCode::UNSUPPORTED_MEDIA_TYPE)}
    let dir=root().join("assets");std::fs::create_dir_all(&dir).map_err(internal)?;
    let name=format!("{}.{}",hex::encode(Sha256::digest(&body)),ext);
    let path=dir.join(&name);if !path.exists(){atomic_write(&path,&body)?;}
    Ok(Json(json!({"path":format!("assets/{name}")})))
}
#[derive(Deserialize)]pub struct AudioRequest{pack:String,card:String,lang:String}
pub async fn studio_audio(State(a):State<Shared>,h:HeaderMap,Json(v):Json<AudioRequest>)->Api{
    authorize(&a,&h)?;
    let phrase={let catalog=a.packs.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;
        catalog.iter().find(|p|p.id==v.pack).and_then(|p|p.cards.iter().find(|c|c.id==v.card)).and_then(|c|c.answers.get(&v.lang)).and_then(|a|a.first()).cloned().ok_or(StatusCode::NOT_FOUND)?};
    // One request per audio; browser can show progress and retry failures.
    match generate_audio(&v.lang,&phrase).await{Ok(_)=>Ok(Json(json!({"ok":true}))),Err(code)=>Ok(Json(json!({"ok":false,"error":format!("Synthèse audio indisponible ({code}). Vérifier Edge TTS dans les logs serveur.")})))}
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn safe_pack_names(){assert!(safe_id("food.01"));assert!(!safe_id("../x"));assert!(!safe_id(".."));}
    #[test]fn draft_validation(){assert!(inspect("@babel 1\n@id test\n[a]\nkind: dictation\nja: 水").is_ok());assert!(inspect("@babel 1\n@id test\n[a]\nja: water").is_err());}
}

#[derive(Deserialize)]pub struct SubtitleRequest{source:String,video:String,lang:String}
// Convert the complete cleaned subtitle batch in a single OpenCC invocation.
// Newlines delimit cues; OpenCC preserves them. No network or shell is involved.
async fn taiwanese_subtitles(lines:&[String])->Result<Vec<String>,String>{
    use tokio::io::AsyncWriteExt;
    if lines.is_empty(){return Ok(vec![])}
    let input=lines.join("\n")+"\n";
    let mut child=tokio::process::Command::new("opencc").args(["-c","s2twp.json"])
        .stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).kill_on_drop(true).spawn()
        .map_err(|e|format!("OpenCC indisponible : {e}"))?;
    let mut stdin=child.stdin.take().ok_or("OpenCC stdin unavailable")?;
    let output=tokio::time::timeout(std::time::Duration::from_secs(10),async move{
        let write=async move{stdin.write_all(input.as_bytes()).await?;stdin.shutdown().await};
        let (sent,output)=tokio::join!(write,child.wait_with_output());
        sent?;output
    }).await.map_err(|_|"Délai de conversion OpenCC dépassé")?.map_err(|e|format!("OpenCC : {e}"))?;
    if !output.status.success(){return Err(format!("OpenCC : {}",String::from_utf8_lossy(&output.stderr).chars().take(200).collect::<String>()))}
    let converted=String::from_utf8(output.stdout).map_err(|_|"OpenCC returned invalid UTF-8")?;
    let rows:Vec<String>=converted.split_terminator('\n').map(str::to_owned).collect();
    if rows.len()!=lines.len()||rows.iter().zip(lines).any(|(out,original)|out.is_empty()!=original.is_empty()){return Err("OpenCC : nombre de lignes incohérent".into())}
    Ok(rows)
}
pub async fn studio_subtitles(State(a):State<Shared>,h:HeaderMap,Json(v):Json<SubtitleRequest>)->Api{
    authorize(&a,&h)?;
    let cues=match babelfish::subtitles::parse(&v.source){Ok(c)=>c,Err(e)=>return Ok(Json(json!({"valid":false,"error":e})))};
    let cleaned:Vec<String>=cues.iter().map(|c|babelfish::subtitles::clean_text(&c.text,&v.lang)).collect();
    let converted=if v.lang=="zh-TW"{match taiwanese_subtitles(&cleaned).await{Ok(rows)=>rows,Err(e)=>return Ok(Json(json!({"valid":false,"error":e})))}}else{cleaned.clone()};
    let rows:Vec<_>=cues.iter().zip(cleaned.iter().zip(converted.iter())).map(|(c,(before,after))|{
        let cue=babelfish::subtitles::Cue{start_ms:c.start_ms,end_ms:c.end_ms,text:after.clone()};
        let result=babelfish::subtitles::card_source(&cue,&v.video,&v.lang);
        json!({"start":c.start_ms,"end":c.end_ms,"text":after,"original":c.text,"converted":before!=after,"source":result.as_ref().ok(),"error":result.as_ref().err()})
    }).collect();
    Ok(Json(json!({"valid":true,"cues":rows})))
}

#[derive(Deserialize)] pub struct MediaMetadata{path:String,description:String,concept:String,tags:String,author:String,source:String,license:String}
fn asset_path(path:&str)->bool{
 let Some(name)=path.strip_prefix("assets/") else{return false};
 let Some((hash,ext))=name.split_once('.') else{return false};
 hash.len()==64&&hash.bytes().all(|b|b.is_ascii_hexdigit())&&["png","jpg","webp"].contains(&ext)
}
pub async fn studio_media_catalog(State(a):State<Shared>,h:HeaderMap)->Api{
 authorize(&a,&h)?;
 let packs=sources()?;let mut assets=std::collections::BTreeMap::<String,Value>::new();
 let dir=root().join("assets");if dir.exists(){for e in std::fs::read_dir(dir).map_err(internal)?{let e=e.map_err(internal)?;let path=format!("assets/{}",e.file_name().to_string_lossy());if asset_path(&path)&&e.file_type().map_err(internal)?.is_file(){assets.insert(path.clone(),json!({"path":path,"description":"","concept":"","tags":"","author":"","source":"","license":"","uses":[]}));}}}
 for (name,description,concept) in [("builtin/rice.svg","rice","food.rice"),("builtin/water.svg","water","food.water"),("builtin/apple.svg","apple","food.apple"),("builtin/egg.svg","egg","food.egg"),("builtin/tea.svg","tea","food.tea"),("builtin/cat.svg","cat",""),("builtin/dog.svg","dog",""),("builtin/book.svg","book",""),("builtin/bus.svg","bus",""),("builtin/three.svg","three",""),("builtin/eat-rice.svg","eat-rice",""),("builtin/drink-water.svg","drink-water",""),("builtin/noodles.svg","noodles","food.noodles"),("builtin/sushi.svg","sushi","food.sushi")] {assets.insert(name.into(),json!({"path":name,"description":description,"concept":concept,"tags":"illustration","author":"Babelfish","source":"packs/illustrations","license":if ["builtin/noodles.svg","builtin/sushi.svg"].contains(&name){"CC0-1.0"}else{""},"uses":[]}));}
 let db=a.db.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;
 let mut q=db.prepare("SELECT path,description,concept,tags,author,source,license FROM media_metadata").map_err(internal)?;
 let rows=q.query_map([],|r|Ok((r.get::<_,String>(0)?,json!({"path":r.get::<_,String>(0)?,"description":r.get::<_,String>(1)?,"concept":r.get::<_,String>(2)?,"tags":r.get::<_,String>(3)?,"author":r.get::<_,String>(4)?,"source":r.get::<_,String>(5)?,"license":r.get::<_,String>(6)?,"uses":[]})))).map_err(internal)?;
 for row in rows{let (path,v)=row.map_err(internal)?;if assets.contains_key(&path){assets.insert(path,v);}}
 let mut missing=std::collections::BTreeMap::<String,Value>::new();
 for (_,_,p) in &packs{for c in &p.cards{if let Some(path)=&c.image{
 let usage=json!({"pack":p.id,"title":p.title,"card":c.id,"concept":c.concept});
 if let Some(asset)=assets.get_mut(path){asset["uses"].as_array_mut().unwrap().push(usage);}
 else if !root().join(path).is_file(){let key=if let (Some(concept),Some(brief))=(&c.concept,&c.image_brief){format!("{}\n{}",concept,brief)}else{path.clone()};let item=missing.entry(key).or_insert_with(||json!({"path":path,"description":c.image_brief,"concept":c.concept,"uses":[]}));item["uses"].as_array_mut().unwrap().push(usage);}
 }}}
 Ok(Json(json!({"assets":assets.into_values().collect::<Vec<_>>(),"missing":missing.into_values().collect::<Vec<_>>()})))
}
pub async fn studio_media_metadata(State(a):State<Shared>,h:HeaderMap,Json(v):Json<MediaMetadata>)->Api{
 authorize(&a,&h)?;
 if shared_svg(&v.path).is_none()&&(!asset_path(&v.path)||!root().join(&v.path).is_file()){return Err(StatusCode::NOT_FOUND)}
 if [&v.description,&v.concept,&v.tags,&v.author,&v.source,&v.license].iter().any(|s|s.chars().count()>1000){return Err(StatusCode::BAD_REQUEST)}
 let db=a.db.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;
 db.execute("INSERT INTO media_metadata(path,description,concept,tags,author,source,license) VALUES(?,?,?,?,?,?,?) ON CONFLICT(path) DO UPDATE SET description=excluded.description,concept=excluded.concept,tags=excluded.tags,author=excluded.author,source=excluded.source,license=excluded.license",params![v.path,v.description,v.concept,v.tags,v.author,v.source,v.license]).map_err(internal)?;
 Ok(Json(json!({"ok":true})))
}

#[cfg(test)]
mod taiwanese_tests{
 use super::*;
 #[tokio::test]
 async fn convert_batch_preserves_alignment(){
  let input=vec!["她也和我在同一个大学".into(),"".into(),"软件和鼠标".into(),"你好。".into()];
  let output=taiwanese_subtitles(&input).await.unwrap();
  assert_eq!(output,vec!["她也和我在同一個大學","","軟體和滑鼠","你好。"]);
  let c=babelfish::subtitles::Cue{start_ms:1250,end_ms:3100,text:output[0].clone()};
  let source=babelfish::subtitles::card_source(&c,"abcdefghijk","zh-TW").unwrap();
  assert!(source.contains("zh-TW: 她也和我在同一個大學"));
  assert!(source.contains("start: 1\nend: 4"));
 }
}
