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
            if !root().join(name).is_file(){warnings.push(format!("{} : image absente ({})",c.id,name));}
        }
        
    }
    let count=pack.cards.iter().filter(|c|c.kind=="video").count();if count>0{warnings.push(format!("{count} extraits vidéo : vérifier les temps et les transcriptions."));}
    warnings
}
pub async fn studio_validate(State(a):State<Shared>,h:HeaderMap,Json(v):Json<Draft>)->Api{
    authorize(&a,&h)?;
    Ok(Json(match inspect(&v.source){
        Ok(p)=>json!({"valid":true,"id":p.id,"title":p.title,"warnings":diagnostics(&p),"cards":p.cards.iter().map(|c|json!({"id":c.id,"kind":c.kind,"stage":c.stage,"concept":c.concept,"skill":c.skill,"tiles":c.tiles,"strokes":c.strokes,"context":c.context,"image":c.image,"image_brief":c.image_brief,"image_missing":c.image.as_ref().is_some_and(|name|!root().join(name).is_file()),"youtube":c.youtube,"start":c.start,"end":c.end,"answers":c.answers})).collect::<Vec<_>>()}),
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
pub async fn studio_subtitles(State(a):State<Shared>,h:HeaderMap,Json(v):Json<SubtitleRequest>)->Api{
    authorize(&a,&h)?;
    let cues=match babelfish::subtitles::parse(&v.source){Ok(c)=>c,Err(e)=>return Ok(Json(json!({"valid":false,"error":e})))};
    let rows:Vec<_>=cues.iter().map(|c|{let result=babelfish::subtitles::card_source(c,&v.video,&v.lang);json!({"start":c.start_ms,"end":c.end_ms,"text":c.text,"source":result.as_ref().ok(),"error":result.as_ref().err()})}).collect();
    Ok(Json(json!({"valid":true,"cues":rows})))
}
