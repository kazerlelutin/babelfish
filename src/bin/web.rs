use axum::{extract::{State,Path},http::{HeaderMap,StatusCode,header},response::{Html,IntoResponse,Response},routing::{get,post},Json,Router};
use babelfish::{Pack,Score,LANGS};
use serde::Deserialize;
use serde_json::{json,Value};
use std::{sync::{Arc,Mutex},collections::HashMap,time::{Instant,Duration,SystemTime,UNIX_EPOCH}};
use argon2::{Argon2,PasswordHash,PasswordVerifier,PasswordHasher,password_hash::SaltString};
use rand::{RngCore,rngs::OsRng};
use totp_rs::{TOTP,Algorithm,Secret};
use rusqlite::{Connection,params};
use unicode_segmentation::UnicodeSegmentation;
use sha2::{Sha256, Digest};
const DB_SCHEMA: &str = "PRAGMA journal_mode=WAL; CREATE TABLE IF NOT EXISTS attempts(ts INTEGER,pack TEXT,card TEXT,lang TEXT,points INTEGER,assistance INTEGER,mistakes INTEGER); CREATE TABLE IF NOT EXISTS mastery(pack TEXT,card TEXT,lang TEXT,level INTEGER NOT NULL,due INTEGER NOT NULL,PRIMARY KEY(pack,card,lang)); CREATE TABLE IF NOT EXISTS concept_mastery(concept TEXT,lang TEXT,skill TEXT,level INTEGER NOT NULL,due INTEGER NOT NULL,PRIMARY KEY(concept,lang,skill)); CREATE TABLE IF NOT EXISTS media_metadata(path TEXT PRIMARY KEY,description TEXT NOT NULL,concept TEXT NOT NULL,tags TEXT NOT NULL,author TEXT NOT NULL,source TEXT NOT NULL,license TEXT NOT NULL); CREATE TABLE IF NOT EXISTS completed_days(ts INTEGER NOT NULL); CREATE TABLE IF NOT EXISTS auth_state(id INTEGER PRIMARY KEY,step INTEGER NOT NULL); INSERT OR IGNORE INTO auth_state VALUES(1,0); CREATE TABLE IF NOT EXISTS sessions(token TEXT PRIMARY KEY, expires INTEGER NOT NULL, epoch TEXT NOT NULL); CREATE TABLE IF NOT EXISTS learning_sessions(pack TEXT,lang TEXT,queue TEXT NOT NULL,cursor INTEGER NOT NULL,PRIMARY KEY(pack,lang)); CREATE TABLE IF NOT EXISTS daily_goals(lang TEXT PRIMARY KEY,target INTEGER NOT NULL CHECK(target BETWEEN 1 AND 100)); CREATE TABLE IF NOT EXISTS offline_receipts(id TEXT PRIMARY KEY, payload_hash TEXT NOT NULL, points INTEGER NOT NULL);";
const SESSION_SECONDS: u64 = 30 * 24 * 3600;
fn digest(s: &str) -> String { hex::encode(Sha256::digest(s.as_bytes())) }
fn required_env(name:&str)->Result<String,Box<dyn std::error::Error>>{
    match std::env::var(name){
        Ok(value) if !value.trim().is_empty()=>Ok(value),
        Ok(_)=>Err(format!("Configuration error: {name} is empty").into()),
        Err(_)=>Err(format!("Configuration error: {name} is missing or not valid UTF-8").into()),
    }
}
fn credential_epoch(a: &App) -> String { digest(&format!("{}\0{}\0{}", a.user, a.hash, std::env::var("BABEL_TOTP_SECRET").unwrap_or_default())) }
type ErrCode=StatusCode;
type Api=Result<Json<Value>,ErrCode>;
type Shared=Arc<App>;
struct App { db:Mutex<Connection>, packs:Mutex<Vec<Pack>>, user:String, hash:String, totp:TOTP, auth:Mutex<Auth>, secure:bool }
#[derive(Default)]
struct Auth { sessions:HashMap<String,Session>, last_attempt:Option<Instant>, last_step:Option<u64>, challenges:HashMap<String,(Instant,u8)>, last_code_attempt:Option<Instant> }
struct Session { expires:Instant, exercise:Option<Exercise>, review:Option<ReviewQueue> }
struct ReviewQueue { cards:Vec<(String,String,String)>, cursor:usize }
struct Exercise { id:String, audio_ready:bool, pack:usize, card:usize, lang:String, score:Score, done:bool, studying:bool, adaptive:bool }
fn token()->String {let mut bytes=[0u8;32];OsRng.fill_bytes(&mut bytes);hex::encode(bytes)}
fn now()->u64 {SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()}
fn cookie(h:&HeaderMap)->Option<String>{h.get_all(header::COOKIE).iter().filter_map(|v|v.to_str().ok()).flat_map(|v|v.split(';')).find_map(|s|s.trim().strip_prefix("babel_session=").map(str::to_owned))}
fn session<'a>(a: &App, auth:&'a mut Auth,h:&HeaderMap)->Result<&'a mut Session,ErrCode>{
    let id=cookie(h).ok_or_else(||{eprintln!("Session rejected: cookie absent");StatusCode::UNAUTHORIZED})?;
    auth.sessions.retain(|_,s|s.expires>Instant::now());
    if id.len()!=64 || !id.bytes().all(|b|b.is_ascii_hexdigit()) {eprintln!("Session rejected: invalid cookie format");return Err(StatusCode::UNAUTHORIZED);}
    let db=a.db.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;
    let expiry=db.query_row("SELECT expires FROM sessions WHERE token=?1 AND epoch=?2 AND expires>?3",params![digest(&id),credential_epoch(a),now() as i64],|r|r.get::<_,i64>(0));
    let expiry=match expiry {Ok(v)=>v as u64,Err(rusqlite::Error::QueryReturnedNoRows)=>{let stored=db.query_row("SELECT expires,epoch FROM sessions WHERE token=?1",[digest(&id)],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?)));match stored{Ok((expires,epoch))=>{if expires<=now() as i64{eprintln!("Session rejected: expired")}else if epoch!=credential_epoch(a){eprintln!("Session rejected: credentials changed")}else{eprintln!("Session rejected: inconsistent session state")}},Err(rusqlite::Error::QueryReturnedNoRows)=>eprintln!("Session rejected: token absent from database"),Err(e)=>return Err(internal(e))};auth.sessions.remove(&id);return Err(StatusCode::UNAUTHORIZED)},Err(e)=>return Err(internal(e))};
    Ok(auth.sessions.entry(id).or_insert_with(||Session{expires:Instant::now()+Duration::from_secs(expiry.saturating_sub(now())),exercise:None,review:None}))
}
fn internal<E:std::fmt::Display>(e:E)->ErrCode{eprintln!("{e}");StatusCode::INTERNAL_SERVER_ERROR}
#[derive(Deserialize)] struct Login { user:String,password:String }
async fn login(State(a):State<Shared>,Json(v):Json<Login>)->Result<Response,ErrCode>{
    {let mut auth=a.auth.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;
    if auth.last_attempt.is_some_and(|t|t.elapsed()<Duration::from_secs(3)){return Err(StatusCode::TOO_MANY_REQUESTS);}
    auth.last_attempt=Some(Instant::now());}
    let hash=a.hash.clone();let password=v.password;
    let password_ok=tokio::task::spawn_blocking(move||PasswordHash::new(&hash).ok().is_some_and(|h|Argon2::default().verify_password(password.as_bytes(),&h).is_ok())).await.map_err(internal)?;
    if !password_ok||v.user!=a.user{return Err(StatusCode::UNAUTHORIZED)}
    let mut auth=a.auth.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;
    auth.challenges.retain(|_,(expiry,_)|*expiry>Instant::now());
    if auth.challenges.len()>=100{return Err(StatusCode::TOO_MANY_REQUESTS)}
    let id=token();auth.challenges.insert(digest(&id),(Instant::now()+Duration::from_secs(300),0));
    let cookie=format!("babel_challenge={id}; Path=/api/login; HttpOnly; SameSite=Strict; Max-Age=300{}",if a.secure{"; Secure"}else{""});
    Ok(([(header::SET_COOKIE,cookie)],Json(json!({"totp_required":true}))).into_response())
}
#[derive(Deserialize)] struct VerifyCode { code:String }
async fn verify_code(State(a):State<Shared>,h:HeaderMap,Json(v):Json<VerifyCode>)->Result<Response,ErrCode>{
    let id=h.get(header::COOKIE).and_then(|v|v.to_str().ok()).and_then(|v|v.split(';').find_map(|s|s.trim().strip_prefix("babel_challenge="))).ok_or(StatusCode::UNAUTHORIZED)?;
    if id.len()!=64||!id.bytes().all(|b|b.is_ascii_hexdigit()){return Err(StatusCode::UNAUTHORIZED)}
    let key=digest(id);let mut auth=a.auth.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;
    auth.challenges.retain(|_,(expiry,_)|*expiry>Instant::now());
    if !auth.challenges.contains_key(&key){return Err(StatusCode::UNAUTHORIZED)}
    if auth.last_code_attempt.is_some_and(|t|t.elapsed()<Duration::from_secs(3)){return Err(StatusCode::TOO_MANY_REQUESTS)}
    auth.last_code_attempt=Some(Instant::now());
    let t=now();let step=t/30;
    if auth.last_step.is_some_and(|s|s>=step)||!a.totp.check(&v.code,t){
        let attempts=&mut auth.challenges.get_mut(&key).unwrap().1;*attempts+=1;
        if *attempts>=5{auth.challenges.remove(&key);return Err(StatusCode::UNAUTHORIZED)}
        return Err(StatusCode::UNPROCESSABLE_ENTITY)
    }
    auth.challenges.remove(&key);
    // Persist the accepted time step so restarting the process cannot replay a code.
    {let db=a.db.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;
    let changed=db.execute("UPDATE auth_state SET step=?1 WHERE id=1 AND step<?1",[step as i64]).map_err(internal)?;
    if changed!=1{return Err(StatusCode::UNAUTHORIZED);}}
    auth.last_step=Some(step);
    auth.sessions.retain(|_,s|s.expires>Instant::now());
    
    if let Some(old)=cookie(&h){auth.sessions.remove(&old);a.db.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?.execute("DELETE FROM sessions WHERE token=?1",[digest(&old)]).map_err(internal)?;}
    let id=token();
    {let db=a.db.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;db.execute("DELETE FROM sessions WHERE expires<=?1 OR epoch<>?2",params![now() as i64,credential_epoch(&a)]).map_err(internal)?;db.execute("INSERT INTO sessions(token,expires,epoch) VALUES(?1,?2,?3)",params![digest(&id),(now()+SESSION_SECONDS) as i64,credential_epoch(&a)]).map_err(internal)?;}
    auth.sessions.insert(id.clone(),Session{expires:Instant::now()+Duration::from_secs(SESSION_SECONDS),exercise:None,review:None});
    let c=format!("babel_session={id}; Path=/; HttpOnly; SameSite=Strict; Max-Age={SESSION_SECONDS}{}",if a.secure{"; Secure"}else{""});
    let mut response=Json(json!({"ok":true})).into_response();response.headers_mut().append(header::SET_COOKIE,c.parse().map_err(internal)?);response.headers_mut().append(header::SET_COOKIE,format!("babel_challenge=; Path=/api/login; HttpOnly; SameSite=Strict; Max-Age=0{}",if a.secure{"; Secure"}else{""}).parse().map_err(internal)?);Ok(response)
}
async fn logout(State(a):State<Shared>,h:HeaderMap)->Result<Response,ErrCode>{
    let mut auth=a.auth.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;
    if let Some(id)=cookie(&h){auth.sessions.remove(&id);a.db.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?.execute("DELETE FROM sessions WHERE token=?1",[digest(&id)]).map_err(internal)?;}
    Ok(([(header::SET_COOKIE,format!("babel_session=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0{}",if a.secure{"; Secure"}else{""}))],Json(json!({"ok":true}))).into_response())
}
pub fn shared_svg(name:&str)->Option<&'static str>{match name{"builtin/rice.svg"=>Some(include_str!("../../packs/illustrations/rice.svg")),"builtin/water.svg"=>Some(include_str!("../../packs/illustrations/water.svg")),"builtin/apple.svg"=>Some(include_str!("../../packs/illustrations/apple.svg")),"builtin/egg.svg"=>Some(include_str!("../../packs/illustrations/egg.svg")),"builtin/tea.svg"=>Some(include_str!("../../packs/illustrations/tea.svg")),"builtin/cat.svg"=>Some(include_str!("../../packs/illustrations/cat.svg")),"builtin/dog.svg"=>Some(include_str!("../../packs/illustrations/dog.svg")),"builtin/book.svg"=>Some(include_str!("../../packs/illustrations/book.svg")),"builtin/bus.svg"=>Some(include_str!("../../packs/illustrations/bus.svg")),"builtin/three.svg"=>Some(include_str!("../../packs/illustrations/three.svg")),"builtin/eat-rice.svg"=>Some(include_str!("../../packs/illustrations/eat-rice.svg")),"builtin/drink-water.svg"=>Some(include_str!("../../packs/illustrations/drink-water.svg")),"builtin/noodles.svg"=>Some(include_str!("../../packs/illustrations/noodles.svg")),"builtin/sushi.svg"=>Some(include_str!("../../packs/illustrations/sushi.svg")),_=>None}}
fn playable(c:&babelfish::Card,lang:&str)->bool{
 c.answers.contains_key(lang)&&c.image.as_ref().map_or(true,|p|shared_svg(p).is_some()||std::path::Path::new("/data/packs").join(p).is_file())
}
fn mastery(db:&Connection,p:&str,c:&str,l:&str)->Result<(i64,i64),ErrCode>{
 match db.query_row("SELECT level,due FROM mastery WHERE pack=?1 AND card=?2 AND lang=?3",params![p,c,l],|r|Ok((r.get(0)?,r.get(1)?))){Ok(v)=>Ok(v),Err(rusqlite::Error::QueryReturnedNoRows)=>Ok((-1,0)),Err(e)=>Err(internal(e))}
}
fn schedule(level:i64,due:i64,t:i64,clean:bool,skip:bool)->(i64,i64){
 if skip||!clean{return ((level-1).max(0),t+600)}
 if level>=1&&t<due{return (level,due)}
 let next=(level+1).clamp(1,6);let days=[0,1,3,7,14,30,60][next as usize];(next,t+days*86400)
}
fn streak(days:&std::collections::BTreeSet<i64>,today:i64)->i64{
 let mut d=if days.contains(&today){today}else{today-1};let mut n=0;while days.contains(&d){n+=1;d-=1}n
}
async fn library(State(a):State<Shared>,h:HeaderMap)->Api{
 let mut auth=a.auth.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;session(&a,&mut auth,&h)?;
 let catalog=a.packs.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;
 let db=a.db.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;
 let mut packs=vec![];let mut due_total=0;let t=now() as i64;
 for (i,p) in catalog.iter().enumerate(){let mut progress=serde_json::Map::new();let mut languages=vec![];
 for l in LANGS{let(mut count,mut known,mut due)=(0,0,0);for c in p.cards.iter().filter(|c|playable(c,l)){if c.kind=="discovery"{continue}count+=1;let (level,date)=mastery(&db,&p.id,&c.id,l)?;if level>=3{known+=1}if level>=0&&date<=t{due+=1}}
 if count>0{languages.push(l);progress.insert(l.into(),json!({"count":count,"known":known,"due":due}));due_total+=due;}}
 packs.push(json!({"index":i,"id":p.id,"title":p.title,"languages":languages,"progress":progress}));}
 let mut q=db.prepare("SELECT lang,count(*),sum(points) FROM attempts GROUP BY lang").map_err(internal)?;
 let stats=q.query_map([],|r|Ok(json!({"lang":r.get::<_,String>(0)?,"count":r.get::<_,i64>(1)?,"xp":r.get::<_,i64>(2)?}))).map_err(internal)?.collect::<Result<Vec<_>,_>>().map_err(internal)?;
 let mut q=db.prepare("SELECT ts FROM attempts WHERE points>0 UNION SELECT ts FROM completed_days").map_err(internal)?;
 let timestamps=q.query_map([],|r|r.get::<_,i64>(0)).map_err(internal)?.collect::<Result<Vec<_>,_>>().map_err(internal)?;let days=timestamps.iter().map(|t|t.div_euclid(86400)).collect::<std::collections::BTreeSet<_>>();
 let today=t/86400;
 Ok(Json(json!({"packs":packs,"stats":stats,"due":due_total,"streak":streak(&days,today),"activity":timestamps,"week":(today-6..=today).map(|d|json!({"day":d,"active":days.contains(&d)})).collect::<Vec<_>>()})))
}


fn daily_goal(db:&Connection,lang:&str)->Result<i64,ErrCode>{
 match db.query_row("SELECT target FROM daily_goals WHERE lang=?1",[lang],|r|r.get(0)){
 Ok(v)=>Ok(v),Err(rusqlite::Error::QueryReturnedNoRows)=>Ok(10),Err(e)=>Err(internal(e))}
}
#[derive(Deserialize)]struct DailyGoal{lang:String,target:i64}
async fn save_daily_goal(State(a):State<Shared>,h:HeaderMap,Json(v):Json<DailyGoal>)->Api{
 let mut auth=a.auth.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;session(&a,&mut auth,&h)?;
 if !LANGS.contains(&v.lang.as_str())||!(1..=100).contains(&v.target){return Err(StatusCode::BAD_REQUEST)}
 let db=a.db.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;
 db.execute("INSERT INTO daily_goals(lang,target) VALUES(?1,?2) ON CONFLICT(lang) DO UPDATE SET target=excluded.target",params![v.lang,v.target]).map_err(internal)?;
 Ok(Json(json!({"lang":v.lang,"target":v.target})))
}
fn activity_history(db:&Connection,lang:&str,t:i64)->Result<Vec<Value>,ErrCode>{
 // Return timestamps rather than UTC day buckets: the client groups by its local calendar.
 // Include a two-day margin for time zones and daylight-saving transitions.
 let mut q=db.prepare("SELECT ts,points,assistance,mistakes FROM attempts WHERE lang=?1 AND ts>=?2 AND ts<=?3 ORDER BY ts").map_err(internal)?;
 let rows=q.query_map(params![lang,t-32*86400,t],|r|Ok(json!({"ts":r.get::<_,i64>(0)?,"xp":r.get::<_,i64>(1)?,"assistance":r.get::<_,i64>(2)?,"mistakes":r.get::<_,i64>(3)?}))).map_err(internal)?.collect::<Result<Vec<_>,_>>().map_err(internal)?;
 Ok(rows)
}
fn progress_report(db:&Connection,packs:&[Pack],t:i64)->Result<Value,ErrCode>{
 let mut report=vec![];
 for lang in LANGS{
  let mut concepts:std::collections::BTreeMap<String,(String, std::collections::BTreeMap<String,(i64,i64)>)>=std::collections::BTreeMap::new();
  let(mut total,mut studied,mut acquired,mut due)=(0,0,0,0);
  let mut skills:std::collections::BTreeMap<String,[i64;4]>=std::collections::BTreeMap::new();
  for p in packs{for c in p.cards.iter().filter(|c|c.kind!="discovery"&&playable(c,lang)){
   let(level,date)=mastery(db,&p.id,&c.id,lang)?;
   total+=1;if level>=0{studied+=1}if level>=3{acquired+=1}if level>=0&&date<=t{due+=1}
   let skill=c.learning_skill();
   let stat=skills.entry(skill.into()).or_default();stat[0]+=1;if level>=0{stat[1]+=1}if level>=3{stat[2]+=1}if level>=0&&date<=t{stat[3]+=1}
   if let Some(key)=&c.concept{
    let label=c.answers.get(lang).and_then(|v|v.first()).cloned().unwrap_or_default();
    let entry=concepts.entry(key.clone()).or_insert_with(||(label,std::collections::BTreeMap::new()));
    if !entry.1.contains_key(skill){entry.1.insert(skill.into(),concept_level(db,key,lang,skill)?);}
   }
  }}
  let mut rows=vec![];let mut known_concepts=0;let mut studied_concepts=0;
  for(id,(label,levels))in concepts{
   let known=levels.values().all(|(level,_)|*level>=3);
   let seen=levels.values().any(|(level,_)|*level>=0);
   if known{known_concepts+=1}if seen{studied_concepts+=1}
   let skills=levels.into_iter().map(|(skill,(level,date))|json!({"skill":skill,"level":level,"due":level>=0&&date<=t})).collect::<Vec<_>>();
   rows.push(json!({"id":id,"label":label,"known":known,"studied":seen,"skills":skills}));
  }
  let (attempts,xp,assisted,mistakes):(i64,i64,i64,i64)=db.query_row("SELECT COUNT(*),COALESCE(SUM(points),0),COALESCE(SUM(CASE WHEN assistance>0 THEN 1 ELSE 0 END),0),COALESCE(SUM(mistakes),0) FROM attempts WHERE lang=?1",[lang],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).map_err(internal)?;
  report.push(json!({"lang":lang,"cards":{"total":total,"studied":studied,"acquired":acquired,"due":due},"skills":skills.into_iter().map(|(skill,v)|json!({"skill":skill,"total":v[0],"studied":v[1],"acquired":v[2],"due":v[3]})).collect::<Vec<_>>(),"concepts":rows,"known_concepts":known_concepts,"studied_concepts":studied_concepts,"attempts":attempts,"xp":xp,"assisted":assisted,"mistakes":mistakes,"daily_goal":daily_goal(db,lang)?,"history":activity_history(db,lang,t)?}));
 }
 Ok(json!({"languages":report}))
}
async fn progress(State(a):State<Shared>,h:HeaderMap)->Api{
 let mut auth=a.auth.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;session(&a,&mut auth,&h)?;
 let catalog=a.packs.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;
 let db=a.db.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;
 Ok(Json(progress_report(&db,&catalog,now() as i64)?))
}
#[derive(Deserialize)]struct Start { pack:usize,lang:String,after:Option<usize>,#[serde(default)] review:bool,#[serde(default)] learn:bool, #[serde(default)] adaptive:bool }
async fn start(State(a):State<Shared>,h:HeaderMap,Json(v):Json<Start>)->Api{
 let mut auth=a.auth.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;let s=session(&a,&mut auth,&h)?;
 if !LANGS.contains(&v.lang.as_str()){return Err(StatusCode::BAD_REQUEST)}
 let catalog=a.packs.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;
 s.review=None;
 let p=catalog.get(v.pack).ok_or(StatusCode::NOT_FOUND)?;
 let db=a.db.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;
 if v.adaptive&&v.learn&&!v.review{return adaptive_start(s,&db,p,v.pack,&v.lang);}
 let mut eligible=vec![];for (i,c) in p.cards.iter().enumerate().filter(|(_,c)|playable(c,&v.lang)){let (level,due)=mastery(&db,&p.id,&c.id,&v.lang)?;if !v.review||(c.kind!="discovery"&&level>=0&&due<=now() as i64){eligible.push((i,c,level));}}
 let offset=match v.after{Some(i)=>i.checked_add(1).ok_or(StatusCode::BAD_REQUEST)?,None=>0};
 if let Some((pos,(i,c,level)))=eligible.iter().enumerate().find(|(_,x)|x.0>=offset){
 let i=*i;let introduced=c.concept.as_ref().is_some_and(|id|p.cards[..i].iter().any(|d|d.kind=="discovery"&&d.concept.as_ref()==Some(id)&&playable(d,&v.lang)));
 let studying=c.kind=="discovery"||(v.learn&&*level<1&&!introduced);
 s.exercise=Some(Exercise{id:token(),audio_ready:false,pack:v.pack,card:i,lang:v.lang.clone(),score:Score::default(),done:false,studying,adaptive:false});
 let mut payload=card_payload(&db,p,c,i,v.pack,&v.lang,*level,pos+1,eligible.len(),eligible.iter().filter(|x|x.0>=offset).count())?;
 if studying {payload["study"]=json!({"answers":c.answers.get(&v.lang),"kind":c.kind,"only":c.kind=="discovery"});}
 Ok(Json(payload))
 }else{s.exercise=None;Ok(Json(json!({"end":true})))}
}

const NEW_CONCEPT_LIMIT:usize=4;
const SESSION_CARD_LIMIT:usize=12;
fn learning_key(c:&babelfish::Card)->String{c.concept.clone().unwrap_or_else(||format!("card:{}",c.id))}
fn learning_queue(db:&Connection,p:&Pack,lang:&str,t:i64)->Result<Vec<String>,ErrCode>{
 let mut new=std::collections::BTreeSet::new();let mut queue=vec![];
 let mut eligible=vec![];
 for c in p.cards.iter().filter(|c|playable(c,lang)){
   let (level,due)=mastery(db,&p.id,&c.id,lang)?;
   eligible.push((c,level,due));
 }
 // Select new notions in authored order, but do not relearn concepts whose
 // scored cards are all already attempted. A discovery belongs to its concept.
 for (c,level,_) in &eligible{
   if c.kind=="discovery"||*level>=0{continue}
   let key=learning_key(c);
   if new.len()<NEW_CONCEPT_LIMIT{new.insert(key);}
 }
 // Preserve the author’s discovery -> practice -> recall ordering.
 for (c,level,_) in &eligible{
   if new.contains(&learning_key(c))&&(c.kind=="discovery"||*level<0){queue.push(c.id.clone());}
 }
 // Use spare slots for weak/due cards, never for standalone discovery cards.
 let mut due:Vec<_>=eligible.iter().filter(|(c,level,date)|c.kind!="discovery"&&*level>=0&&*date<=t&&!queue.contains(&c.id)).collect();
 due.sort_by_key(|(_,level,date)|(*level,*date));
 for (c,_,_) in due{if queue.len()>=SESSION_CARD_LIMIT{break}queue.push(c.id.clone());}
 Ok(queue)
}
fn adaptive_start(s:&mut Session,db:&Connection,p:&Pack,pi:usize,lang:&str)->Api{
 let saved=db.query_row("SELECT queue,cursor FROM learning_sessions WHERE pack=?1 AND lang=?2",params![p.id,lang],|r|Ok((r.get::<_,String>(0)?,r.get::<_,usize>(1)?)));
 let (queue,mut cursor):(Vec<String>,usize)=match saved{
  Ok((raw,cursor))=>(serde_json::from_str(&raw).map_err(internal)?,cursor),
  Err(rusqlite::Error::QueryReturnedNoRows)=>{
   let q=learning_queue(db,p,lang,now() as i64)?;
   db.execute("INSERT INTO learning_sessions VALUES(?1,?2,?3,0)",params![p.id,lang,serde_json::to_string(&q).map_err(internal)?]).map_err(internal)?;(q,0)
  },Err(e)=>return Err(internal(e))
 };
 while let Some(id)=queue.get(cursor){
  if let Some((i,c))=p.cards.iter().enumerate().find(|(_,c)|&c.id==id&&playable(c,lang)){
   let (level,_)=mastery(db,&p.id,&c.id,lang)?;
   let introduced=c.concept.as_ref().is_some_and(|key|queue[..cursor].iter().any(|id|p.cards.iter().any(|d|&d.id==id&&d.kind=="discovery"&&d.concept.as_ref()==Some(key))));
   let studying=c.kind=="discovery"||(level<1&&!introduced);
   s.exercise=Some(Exercise{id:token(),audio_ready:false,pack:pi,card:i,lang:lang.into(),score:Score::default(),done:false,studying,adaptive:true});
   let mut payload=card_payload(db,p,c,i,pi,lang,level,cursor+1,queue.len(),queue.len()-cursor)?;
   if studying{payload["study"]=json!({"answers":c.answers.get(lang),"kind":c.kind,"only":c.kind=="discovery"});}
   payload["adaptive"]=json!(true);return Ok(Json(payload))
  }
  cursor+=1;db.execute("UPDATE learning_sessions SET cursor=?3 WHERE pack=?1 AND lang=?2",params![p.id,lang,cursor]).map_err(internal)?;
 }
 db.execute("DELETE FROM learning_sessions WHERE pack=?1 AND lang=?2",params![p.id,lang]).map_err(internal)?;
 s.exercise=None;Ok(Json(json!({"end":true,"adaptive":true})))
}
fn advance_learning(db:&Connection,p:&Pack,c:&babelfish::Card,lang:&str,retry:bool)->Result<(),ErrCode>{
 let (raw,cursor):(String,usize)=db.query_row("SELECT queue,cursor FROM learning_sessions WHERE pack=?1 AND lang=?2",params![p.id,lang],|r|Ok((r.get(0)?,r.get(1)?))).map_err(internal)?;
 let mut queue:Vec<String>=serde_json::from_str(&raw).map_err(internal)?;
 if queue.get(cursor)!=Some(&c.id){return Err(StatusCode::CONFLICT)}
 if retry&&queue.iter().filter(|id|*id==&c.id).count()==1&&queue.len().saturating_sub(cursor+1)>=2{queue.push(c.id.clone());}
 db.execute("UPDATE learning_sessions SET cursor=cursor+1,queue=?3 WHERE pack=?1 AND lang=?2",params![p.id,lang,serde_json::to_string(&queue).map_err(internal)?]).map_err(internal)?;Ok(())
}
fn concept_progress(db:&Connection,c:&babelfish::Card,lang:&str)->Result<Option<Value>,ErrCode>{
 let Some(id)=c.concept.as_ref() else{return Ok(None)};
 let mut levels=serde_json::Map::new();
 for skill in babelfish::SKILLS {
 let (level,_)=concept_level(db,id,lang,skill)?;
 levels.insert(skill.into(),json!(level));
 }
 Ok(Some(json!({"skills":levels,"current":c.learning_skill()})))
}
fn concept_level(db:&Connection,id:&str,lang:&str,skill:&str)->Result<(i64,i64),ErrCode>{
 match db.query_row("SELECT level,due FROM concept_mastery WHERE concept=?1 AND lang=?2 AND skill=?3",params![id,lang,skill],|r|Ok((r.get(0)?,r.get(1)?))){Ok(v)=>Ok(v),Err(rusqlite::Error::QueryReturnedNoRows)=>Ok((-1,0)),Err(e)=>Err(internal(e))}
}
fn card_payload(db:&Connection,p:&Pack,c:&babelfish::Card,i:usize,pack:usize,lang:&str,level:i64,position:usize,length:usize,remaining:usize)->Result<Value,ErrCode>{
 Ok(json!({"position":position,"length":length,"remaining":remaining,"pack":pack,"lang":lang,"card":i,"pack_title":p.title.as_deref().unwrap_or(&p.id),"mastery":level,"skill":c.learning_skill(),"concept_progress":concept_progress(db,c,lang)?,"context":if c.kind=="production"{&c.context}else{"🔊 → ✎"},"cue":if c.kind!="production"{&c.context}else{""},"kind":c.kind,"tiles":if ["compose","recognize"].contains(&c.kind.as_str()){let mut tiles=c.tiles.clone();use rand::seq::SliceRandom;tiles.shuffle(&mut rand::thread_rng());tiles}else{vec![]},"model":if c.kind=="trace"{Some(&c.strokes)}else{None},"stage":c.stage,"video":if c.kind=="video"{Some(json!({"id":c.youtube,"start":c.start.unwrap_or(0),"end":c.end}))}else{None},"hints":c.answers.keys().filter(|l|l.as_str()!=lang).collect::<Vec<_>>(),"image":if c.image.is_some()||builtin_image(&p.id,&c.id).is_some(){Some(format!("/api/image/{}/{}",pack,i))}else{None}}))
}
#[derive(Deserialize)]struct GlobalReview { #[serde(default)] restart:bool, #[serde(default)] focus:Option<Focus> }
#[derive(Deserialize,Clone)]struct Focus { lang:String, skill:String }
fn focus_queue(db:&Connection,packs:&[Pack],focus:&Focus,t:i64)->Result<Vec<(String,String,String)>,ErrCode>{
 if !LANGS.contains(&focus.lang.as_str())||!babelfish::SKILLS.contains(&focus.skill.as_str()){return Err(StatusCode::BAD_REQUEST)}
 let mut candidates=vec![];
 for p in packs{for c in &p.cards{if c.kind=="discovery"||c.learning_skill()!=focus.skill||!playable(c,&focus.lang){continue}let(level,due)=mastery(db,&p.id,&c.id,&focus.lang)?;if level<0{continue}let weakness=if let Some(id)=&c.concept{concept_level(db,id,&focus.lang,&focus.skill)?.0}else{level};if level>=3&&weakness>=3{continue}candidates.push((due>t,weakness.max(0),level,due,p.id.clone(),c.id.clone(),focus.lang.clone()));}}
 candidates.sort();Ok(candidates.into_iter().take(12).map(|(_,_,_,_,p,c,l)|(p,c,l)).collect())
}
async fn global_review(State(a):State<Shared>,h:HeaderMap,Json(v):Json<GlobalReview>)->Api{
 let mut auth=a.auth.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;let s=session(&a,&mut auth,&h)?;
 let catalog=a.packs.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;
 let db=a.db.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;
 if v.restart||s.review.is_none(){
 if let Some(focus)=&v.focus{let cards=focus_queue(&db,&catalog,focus,now() as i64)?;s.review=Some(ReviewQueue{cards,cursor:0});s.exercise=None;}else{
 let mut due_cards=vec![];let t=now() as i64;
 for p in catalog.iter(){for c in &p.cards{for l in LANGS{if c.kind=="discovery"||!playable(c,l){continue}let(level,due)=mastery(&db,&p.id,&c.id,l)?;if level>=0&&due<=t{due_cards.push((due,p.id.clone(),c.id.clone(),l.to_owned()))}}}}
 due_cards.sort();s.review=Some(ReviewQueue{cards:due_cards.into_iter().map(|(_,p,c,l)|(p,c,l)).collect(),cursor:0});s.exercise=None;}
 }else if s.exercise.as_ref().is_some_and(|e|e.done){if let Some(q)=s.review.as_mut(){q.cursor+=1} s.exercise=None;}
 let q=s.review.as_mut().ok_or(StatusCode::CONFLICT)?;
 while let Some((pid,cid,lang))=q.cards.get(q.cursor){
 if let Some((pi,p))=catalog.iter().enumerate().find(|(_,p)|&p.id==pid){
 if let Some((ci,c))=p.cards.iter().enumerate().find(|(_,c)|&c.id==cid&&playable(c,lang)){
 let (level,_)=mastery(&db,pid,cid,lang)?;
 if s.exercise.as_ref().map_or(true,|e|e.pack!=pi||e.card!=ci||e.lang!=*lang){s.exercise=Some(Exercise{id:token(),audio_ready:false,pack:pi,card:ci,lang:lang.clone(),score:Score::default(),done:false,studying:false,adaptive:false});}
 return Ok(Json(card_payload(&db,p,c,ci,pi,lang,level,q.cursor+1,q.cards.len(),q.cards.len()-q.cursor)?))
 }}
 q.cursor+=1;s.exercise=None;
 }
 s.review=None;s.exercise=None;Ok(Json(json!({"end":true})))
}
#[derive(Deserialize)]struct Action{kind:String,value:Option<String>}
async fn action(State(a):State<Shared>,h:HeaderMap,Json(v):Json<Action>)->Api{
    if v.kind=="audio"{return prepare_exercise_audio(&a,&h).await;}
    let mut auth=a.auth.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;let s=session(&a,&mut auth,&h)?;
    let e=s.exercise.as_mut().filter(|e|!e.done).ok_or(StatusCode::CONFLICT)?;
    let catalog=a.packs.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;
    let p=catalog.get(e.pack).ok_or(StatusCode::CONFLICT)?;let c=p.cards.get(e.card).ok_or(StatusCode::CONFLICT)?;let answers=c.answers.get(&e.lang).ok_or(StatusCode::CONFLICT)?;
    let value=v.value.as_deref().unwrap_or("");
    if e.studying {if v.kind!="study_done"{return Ok(Json(json!({"study_required":true,"score":e.score.points(),"study":{"answers":answers,"kind":c.kind,"only":c.kind=="discovery"}})))}if c.kind=="discovery"{if e.adaptive{let db=a.db.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;advance_learning(&db,p,c,&e.lang,false)?;}e.studying=false;e.done=true;return Ok(Json(json!({"study_done":true,"discovery_done":true})));}e.studying=false;e.score=Score::default();e.audio_ready=false;return Ok(Json(json!({"study_done":true,"score":10})));}
    if v.kind=="study_done"{return Err(StatusCode::BAD_REQUEST)}
    let mut result=json!({});
    match v.kind.as_str(){
        "model"=>{if c.kind!="trace"{return Err(StatusCode::BAD_REQUEST)} e.score.hint("model",2);},
        "hint"=>{let other=c.answers.get(value).filter(|_|value!=e.lang).ok_or(StatusCode::BAD_REQUEST)?;e.score.hint(value,3);result["text"]=json!(other[0]);},
        "first"=>{e.score.hint("first",2);result["text"]=json!(answers[0].graphemes(true).next().unwrap_or(""));},

        "trace"|"answer"|"skip"=>{
            if v.kind=="answer"&&value.trim().is_empty(){return Err(StatusCode::BAD_REQUEST);}
            let correct=if v.kind=="trace"{if c.kind!="trace"{return Err(StatusCode::BAD_REQUEST)} let strokes:Vec<Vec<(u16,u16)>>=serde_json::from_str(value).map_err(|_|StatusCode::BAD_REQUEST)?;trace_matches(&strokes,&c.strokes)}else{if c.kind=="trace"&&v.kind!="skip"{return Err(StatusCode::BAD_REQUEST)}babelfish::matches(value,answers)};
            if v.kind!="skip"&&!correct{e.score.mistakes=e.score.mistakes.saturating_add(1);result["text"]=json!("×");}
            else {
                let points=if v.kind=="skip"{0}else{e.score.points()};
                let mut db=a.db.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;let tx=db.transaction().map_err(internal)?;let t=now() as i64;
                let (level,due)=mastery(&tx,&p.id,&c.id,&e.lang)?;
                let (level,due)=schedule(level,due,t,e.score.spent==0&&e.score.mistakes==0,v.kind=="skip");
                tx.execute("INSERT INTO attempts(ts,pack,card,lang,points,assistance,mistakes) VALUES(?,?,?,?,?,?,?)",params![t,p.id,c.id,e.lang,points,e.score.spent,e.score.mistakes]).map_err(internal)?;
                tx.execute("INSERT INTO mastery(pack,card,lang,level,due) VALUES(?,?,?,?,?) ON CONFLICT(pack,card,lang) DO UPDATE SET level=excluded.level,due=excluded.due",params![p.id,c.id,e.lang,level,due]).map_err(internal)?;
                if let Some(id)=c.concept.as_ref(){let skill=c.learning_skill();let (old,due)=concept_level(&tx,id,&e.lang,skill)?;let (next,due)=schedule(old,due,t,e.score.spent==0&&e.score.mistakes==0,v.kind=="skip");tx.execute("INSERT INTO concept_mastery(concept,lang,skill,level,due) VALUES(?,?,?,?,?) ON CONFLICT(concept,lang,skill) DO UPDATE SET level=excluded.level,due=excluded.due",params![id,e.lang,skill,next,due]).map_err(internal)?;}
                let concept=concept_progress(&tx,c,&e.lang)?;
                if v.kind!="skip"{tx.execute("INSERT INTO completed_days(ts) VALUES(?)",[t]).map_err(internal)?;}if e.adaptive{advance_learning(&tx,p,c,&e.lang,v.kind=="skip"||e.score.spent>0||e.score.mistakes>0)?;}tx.commit().map_err(internal)?;
                e.done=true;result=json!({"done":true,"text":answers[0],"awarded":points,"mastery":level,"due":due,"concept_progress":concept});
            }
        },
        _=>return Err(StatusCode::BAD_REQUEST)
    }
    result["score"]=json!(e.score.points());Ok(Json(result))
}
async fn image(State(a):State<Shared>,h:HeaderMap,Path((p,c)):Path<(usize,usize)>)->Result<Response,ErrCode>{
    {let mut auth=a.auth.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;session(&a,&mut auth,&h)?;}
    let (pack_id,card)={let catalog=a.packs.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;let pack=catalog.get(p).ok_or(StatusCode::NOT_FOUND)?;(pack.id.clone(),pack.cards.get(c).cloned().ok_or(StatusCode::NOT_FOUND)?)};
    if card.image.is_none(){let svg=builtin_image(&pack_id,&card.id).ok_or(StatusCode::NOT_FOUND)?;return Ok(([(header::CONTENT_TYPE,"image/svg+xml"),(header::CACHE_CONTROL,"private, max-age=86400")],svg).into_response());}
    let name=card.image.as_ref().ok_or(StatusCode::NOT_FOUND)?;
    if let Some(svg)=shared_svg(name){return Ok(([(header::CONTENT_TYPE,"image/svg+xml"),(header::CACHE_CONTROL,"private, max-age=86400")],svg).into_response());}
    let root=std::fs::canonicalize("/data/packs").map_err(internal)?;
    let path=std::fs::canonicalize(root.join(name)).map_err(|_|StatusCode::NOT_FOUND)?;
    if !path.starts_with(&root){return Err(StatusCode::FORBIDDEN);}
    let mime=match path.extension().and_then(|x|x.to_str()){Some("png")=>"image/png",Some("jpg"|"jpeg")=>"image/jpeg",Some("webp")=>"image/webp",_=>return Err(StatusCode::UNSUPPORTED_MEDIA_TYPE)};
    let bytes=tokio::fs::read(path).await.map_err(internal)?;
    Ok(([(header::CONTENT_TYPE,mime),(header::CACHE_CONTROL,"private, no-store")],bytes).into_response())
}
async fn prepare_exercise_audio(a:&Shared,h:&HeaderMap)->Api{
    let (id,pack,card,lang,phrase,cost)={
        let mut auth=a.auth.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;
        let e=session(a,&mut auth,h)?.exercise.as_ref().filter(|e|!e.done).ok_or(StatusCode::CONFLICT)?;
        let catalog=a.packs.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;
        let c=catalog.get(e.pack).and_then(|p|p.cards.get(e.card)).ok_or(StatusCode::CONFLICT)?;
        let phrase=c.answers.get(&e.lang).and_then(|v|v.first()).ok_or(StatusCode::CONFLICT)?.clone();
        (e.id.clone(),e.pack,e.card,e.lang.clone(),phrase,if !e.studying&&["production","video"].contains(&c.kind.as_str()){1}else{0})
    };
    if generate_audio(&lang,&phrase).await.is_err(){return Ok(Json(json!({"audio_error":true})))}
    let mut auth=a.auth.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;
    let e=session(a,&mut auth,h)?.exercise.as_mut().filter(|e|e.id==id&&!e.done).ok_or(StatusCode::CONFLICT)?;
    e.score.hint("audio",cost);e.audio_ready=true;
    Ok(Json(json!({"score":e.score.points(),"audio":format!("/api/audio/{pack}/{card}")})))
}
async fn audio(State(a):State<Shared>,h:HeaderMap,Path((p,c)):Path<(usize,usize)>)->Result<Response,ErrCode>{
    let (lang,phrase)={let mut auth=a.auth.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;let e=session(&a,&mut auth,&h)?.exercise.as_ref().filter(|e|e.pack==p&&e.card==c&&!e.done&&e.audio_ready).ok_or(StatusCode::CONFLICT)?;
        let catalog=a.packs.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;let card=catalog.get(p).and_then(|p|p.cards.get(c)).ok_or(StatusCode::CONFLICT)?;(e.lang.clone(),card.answers.get(&e.lang).and_then(|v|v.first()).ok_or(StatusCode::CONFLICT)?.clone())};
    let path=generate_audio(&lang,&phrase).await?;
    let bytes=tokio::fs::read(path).await.map_err(internal)?;
    Ok(([(header::CONTENT_TYPE,"audio/mpeg"),(header::CACHE_CONTROL,"private, no-store")],bytes).into_response())
}
async fn generate_audio(lang:&str,phrase:&str)->Result<String,ErrCode>{
    let voice=match lang{"zh-TW"=>"zh-TW-HsiaoChenNeural","ja"=>"ja-JP-NanamiNeural","ko"=>"ko-KR-SunHiNeural","th"=>"th-TH-PremwadeeNeural",_=>return Err(StatusCode::BAD_REQUEST)};
    // Content-addressed cache; no user input is used as a path or shell command.
    use std::hash::{Hash,Hasher};
    let mut hasher=std::collections::hash_map::DefaultHasher::new();voice.hash(&mut hasher);phrase.hash(&mut hasher);
    let path=format!("/data/audio/{:016x}.mp3",hasher.finish());
    if !std::fs::metadata(&path).is_ok_and(|m|m.is_file()&&m.len()>0){
        let tmp=format!("/data/audio/{}.tmp.mp3",token());
        let mut cmd=tokio::process::Command::new("edge-tts");cmd.kill_on_drop(true).args(["--voice",voice,"--text",phrase,"--write-media",&tmp]);
        let result=tokio::time::timeout(Duration::from_secs(30),cmd.output()).await;
        match result {Ok(Ok(out)) if out.status.success()=>{},other=>{match other{Ok(Ok(out))=>eprintln!("TTS failed ({}): {}",out.status,String::from_utf8_lossy(&out.stderr).chars().take(500).collect::<String>()),Ok(Err(e))=>eprintln!("TTS launch failed: {e}"),Err(_)=>eprintln!("TTS timed out")}let _=tokio::fs::remove_file(&tmp).await;return Err(StatusCode::BAD_GATEWAY)}}
        if !tokio::fs::metadata(&tmp).await.is_ok_and(|m|m.is_file()&&m.len()>0){let _=tokio::fs::remove_file(&tmp).await;eprintln!("TTS returned empty audio");return Err(StatusCode::BAD_GATEWAY)}
        tokio::fs::rename(tmp,&path).await.map_err(internal)?;
    }
    Ok(path)
}
// Studio implementation shares the authenticated session and parser.
#[path = "studio/mod.rs"]
mod studio;
use studio::*;
// Compare ordered stroke geometry on the normalized 1000 x 1000 canvas.
fn trace_matches(actual:&[Vec<(u16,u16)>],model:&[Vec<(u16,u16)>])->bool{
    if actual.len()!=model.len()||actual.is_empty(){return false}
    fn distance(a:(u16,u16),b:(u16,u16))->f64{(f64::from(a.0)-f64::from(b.0)).hypot(f64::from(a.1)-f64::from(b.1))}
    fn samples(p:&[(u16,u16)])->Vec<(u16,u16)>{
        let mut lengths=vec![0.0];for w in p.windows(2){lengths.push(lengths.last().copied().unwrap()+distance(w[0],w[1]));}
        let total=*lengths.last().unwrap();
        (0..=16).map(|i|{let target=total*i as f64/16.;let j=lengths.partition_point(|&x|x<target).clamp(1,p.len()-1);let d=lengths[j]-lengths[j-1];let t=if d>0.{(target-lengths[j-1])/d}else{0.};let a=p[j-1];let b=p[j];((f64::from(a.0)+(f64::from(b.0)-f64::from(a.0))*t) as u16,(f64::from(a.1)+(f64::from(b.1)-f64::from(a.1))*t) as u16)}).collect()
    }
    actual.iter().zip(model).all(|(a,b)|{
        if !(2..=2048).contains(&a.len())||a.iter().any(|&(x,y)|x>1000||y>1000){return false}
        let aa=samples(a);let bb=samples(b);let ds:Vec<_>=aa.iter().zip(bb).map(|(&x,y)|distance(x,y)).collect();
        ds[0]<180.&&ds[16]<180.&&ds.iter().sum::<f64>()/17.<115.&&ds.iter().all(|&d|d<260.)
    })
}
#[cfg(test)]
mod trace_tests{
    use super::*;
    #[test]fn ordered_geometry(){let m=vec![vec![(100,500),(900,500)]];assert!(trace_matches(&m,&m));assert!(!trace_matches(&[vec![(900,500),(100,500)]],&m));assert!(!trace_matches(&[vec![(100,500),(100,500)]],&m));}
}
fn builtin_image(pack:&str, card:&str)->Option<&'static str>{
    if pack=="pathway.water"&&["image","audio"].contains(&card){return Some(include_str!("../../packs/illustrations/water.svg"));}
    if pack!="starter.food"&&pack!="pathway.restaurant"{return None;}
    Some(match card {
        "rice"=>include_str!("../../packs/illustrations/rice.svg"),
        "water"=>include_str!("../../packs/illustrations/water.svg"),
        "apple"=>include_str!("../../packs/illustrations/apple.svg"),
        "egg"=>include_str!("../../packs/illustrations/egg.svg"),
        "tea"=>include_str!("../../packs/illustrations/tea.svg"),
        "cat"=>include_str!("../../packs/illustrations/cat.svg"),
        "dog"=>include_str!("../../packs/illustrations/dog.svg"),
        "book"=>include_str!("../../packs/illustrations/book.svg"),
        "bus"=>include_str!("../../packs/illustrations/bus.svg"),
        "three"=>include_str!("../../packs/illustrations/three.svg"),
        "eat-rice"=>include_str!("../../packs/illustrations/eat-rice.svg"),
        "drink-water"=>include_str!("../../packs/illustrations/drink-water.svg"),
        _=>return None,
    })
}
fn enrollment_uri(user: &str, secret: &str) -> String {
    fn encode(s: &str) -> String {
        let mut out = String::new();
        for b in s.bytes() {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { out.push(b as char); }
            else { out.push_str(&format!("%{b:02X}")); }
        }
        out
    }
    format!("otpauth://totp/Babelfish:{}?secret={}&issuer=Babelfish&algorithm=SHA1&digits=6&period=30", encode(user), encode(secret))
}
fn print_enrollment(user: &str, secret: &str) -> Result<(), Box<dyn std::error::Error>> {
    use qrcode::{QrCode, Color};
    let qr = QrCode::new(enrollment_uri(user, secret).as_bytes())?;
    // Explicit white background and black modules, including a four-module quiet zone.
    let width = qr.width() as isize;
    eprintln!("Scan this QR code with your authenticator. Keep it private.");
    for y in -4..width+4 {
        let mut line = String::new();
        for x in -4..width+4 {
            let dark = x>=0 && y>=0 && x<width && y<width && qr[(x as usize,y as usize)]==Color::Dark;
            line.push_str(if dark { "\x1b[40m  " } else { "\x1b[47m  " });
        }
        eprintln!("{line}\x1b[0m");
    }
    Ok(())
}
#[cfg(test)]
mod enrollment_tests {
    use super::*;
    #[test]
    fn uri_encodes_account() {
        assert_eq!(enrollment_uri("a+b @台", "ABC234"), "otpauth://totp/Babelfish:a%2Bb%20%40%E5%8F%B0?secret=ABC234&issuer=Babelfish&algorithm=SHA1&digits=6&period=30");
    }
}

#[derive(Deserialize)]struct ZhuyinQuery{reading:String}
fn zhuyin_key(s:&str)->String{s.chars().filter(|c|!c.is_whitespace()&&*c!='ˉ').collect()}
fn zhuyin_index()->Result<&'static HashMap<String,Vec<String>>,ErrCode>{
 static INDEX:std::sync::OnceLock<HashMap<String,Vec<String>>>=std::sync::OnceLock::new();
 if let Some(index)=INDEX.get(){return Ok(index)}
 // Debian unicode-data ships compressed Unihan readings. Python is already
 // installed for TTS and backups; extract only the public readings table.
 let out=std::process::Command::new("python3").args(["-c",include_str!("../../tools/zhuyin.py")]).output().map_err(internal)?;
 if !out.status.success(){eprintln!("Zhuyin dictionary unavailable: {}",String::from_utf8_lossy(&out.stderr));return Err(StatusCode::SERVICE_UNAVAILABLE)}
 let index:HashMap<String,Vec<String>>=serde_json::from_slice(&out.stdout).map_err(internal)?;
 let _=INDEX.set(index);Ok(INDEX.get().unwrap())
}
async fn zhuyin_candidates(State(a):State<Shared>,h:HeaderMap,Json(v):Json<ZhuyinQuery>)->Api{
 {let mut auth=a.auth.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;session(&a,&mut auth,&h)?;}
 let reading=zhuyin_key(&v.reading);
 if reading.is_empty()||reading.chars().count()>4||!reading.chars().all(|c|('\u{3105}'..='\u{3129}').contains(&c)||"ˊˇˋ˙".contains(c)){return Err(StatusCode::BAD_REQUEST)}
 let candidates=tokio::task::spawn_blocking(move||{let index=zhuyin_index()?;Ok::<_,ErrCode>(index.get(&reading).cloned().unwrap_or_default())}).await.map_err(internal)??;
 Ok(Json(json!({"candidates":candidates})))
}

fn kana_key(s:&str)->String{
 s.chars().map(|c|if ('ァ'..='ヶ').contains(&c){char::from_u32(c as u32-96).unwrap_or(c)}else{c}).collect()
}
fn kana_candidates_for(reading:&str)->Result<Vec<String>,ErrCode>{
 static INDEX:std::sync::OnceLock<HashMap<String,Vec<String>>>=std::sync::OnceLock::new();
 if INDEX.get().is_none(){
  let output=std::process::Command::new("python3").args(["-c",include_str!("../../tools/kana.py")]).output().map_err(internal)?;
  if !output.status.success(){eprintln!("SKK dictionary unavailable");return Err(StatusCode::SERVICE_UNAVAILABLE)}
  let index=serde_json::from_slice(&output.stdout).map_err(internal)?;
  let _=INDEX.set(index);
 }
 Ok(INDEX.get().unwrap().get(reading).cloned().unwrap_or_default())
}
async fn kana_candidates(State(a):State<Shared>,h:HeaderMap,Json(v):Json<ZhuyinQuery>)->Api{
 {let mut auth=a.auth.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;session(&a,&mut auth,&h)?;}
 let reading=kana_key(&v.reading);
 if reading.is_empty()||reading.chars().count()>32||!reading.chars().all(|c|('ぁ'..='ゖ').contains(&c)||c=='ー'){return Err(StatusCode::BAD_REQUEST)}
 let candidates=tokio::task::spawn_blocking(move||kana_candidates_for(&reading)).await.map_err(internal)??;
 Ok(Json(json!({"candidates":candidates})))
}
#[cfg(test)]#[test]fn kana_normalization(){assert_eq!(kana_key("カタカナ"),"かたかな");assert_eq!(kana_key("みず"),"みず");}

#[derive(Deserialize)]struct OfflineRequest{pack:usize,lang:String}
fn offline_kind(c:&babelfish::Card)->bool{matches!(c.kind.as_str(),"production"|"dictation"|"script")}
fn offline_revision(c:&babelfish::Card,lang:&str)->String{
 digest(&json!([c.id,c.kind,c.context,c.image,c.concept,c.skill,c.answers.get(lang)]).to_string())
}
async fn offline_pack(State(a):State<Shared>,h:HeaderMap,Json(v):Json<OfflineRequest>)->Api{
 {let mut auth=a.auth.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;session(&a,&mut auth,&h)?;}
 if !LANGS.contains(&v.lang.as_str()){return Err(StatusCode::BAD_REQUEST)}
 let catalog=a.packs.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;
 let p=catalog.get(v.pack).ok_or(StatusCode::NOT_FOUND)?;
 let cards=p.cards.iter().enumerate().filter(|(_,c)|offline_kind(c)&&playable(c,&v.lang)).take(100).map(|(i,c)|json!({
 "id":c.id,"kind":c.kind,"context":c.context,"answers":c.answers.get(&v.lang),"revision":offline_revision(c,&v.lang),
 "image":if c.image.is_some()||builtin_image(&p.id,&c.id).is_some(){Some(format!("/api/image/{}/{}",v.pack,i))}else{None},
 "audio":if c.kind=="dictation"{Some(format!("/api/offline/audio/{}/{}/{}",v.pack,i,v.lang))}else{None}
 })).collect::<Vec<_>>();
 Ok(Json(json!({"pack":p.id,"title":p.title.as_deref().unwrap_or(&p.id),"lang":v.lang,"cards":cards})))
}
async fn offline_audio(State(a):State<Shared>,h:HeaderMap,Path((p,c,lang)):Path<(usize,usize,String)>)->Result<Response,ErrCode>{
 {let mut auth=a.auth.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;session(&a,&mut auth,&h)?;}
 let phrase={let catalog=a.packs.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;let card=catalog.get(p).and_then(|p|p.cards.get(c)).filter(|c|c.kind=="dictation"&&playable(c,&lang)).ok_or(StatusCode::NOT_FOUND)?;card.answers.get(&lang).and_then(|v|v.first()).ok_or(StatusCode::NOT_FOUND)?.clone()};
 let path=generate_audio(&lang,&phrase).await?;
 let bytes=tokio::fs::read(path).await.map_err(internal)?;
 Ok(([(header::CONTENT_TYPE,"audio/mpeg"),(header::CACHE_CONTROL,"private, no-store")],bytes).into_response())
}

#[derive(Deserialize,serde::Serialize)]struct OfflineAttempt{id:String,pack:String,card:String,lang:String,revision:String,answer:String,skip:bool,mistakes:u32,ts:i64}
#[derive(Deserialize)]struct OfflineSync{events:Vec<OfflineAttempt>}
fn sync_attempt(db:&mut Connection,packs:&[Pack],e:&OfflineAttempt,t:i64)->Result<Value,ErrCode>{
 let reject=|reason:&str|json!({"id":e.id,"status":"rejected","reason":reason});
 if e.id.len()!=36||!e.id.bytes().all(|b|b.is_ascii_hexdigit()||b==b'-')||e.answer.len()>8192||e.mistakes>10000||!LANGS.contains(&e.lang.as_str())||e.ts<t-90*86400||e.ts>t+300{return Ok(reject("invalid_attempt"))}
 let hash=digest(&serde_json::to_string(e).map_err(internal)?);
 let tx=db.transaction().map_err(internal)?;
 match tx.query_row("SELECT payload_hash,points FROM offline_receipts WHERE id=?1",[&e.id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,i64>(1)?))){
 Ok((old,points))=>return Ok(if old==hash{json!({"id":e.id,"status":"duplicate","points":points})}else{reject("id_conflict")}),
 Err(rusqlite::Error::QueryReturnedNoRows)=>{},Err(err)=>return Err(internal(err))
 }
 let Some(p)=packs.iter().find(|p|p.id==e.pack)else{return Ok(reject("pack_missing"))};
 let Some(c)=p.cards.iter().find(|c|c.id==e.card&&offline_kind(c)&&playable(c,&e.lang))else{return Ok(reject("card_missing"))};
 if offline_revision(c,&e.lang)!=e.revision{return Ok(reject("card_changed"))}
 let Some(answers)=c.answers.get(&e.lang)else{return Ok(reject("card_missing"))};
 if !e.skip&&!babelfish::matches(&e.answer,answers){return Ok(reject("wrong_answer"))}
 let points=if e.skip{0}else{10u32.saturating_sub(e.mistakes.saturating_mul(2))};
 let ts=e.ts.min(t);
 let last:Option<i64>=tx.query_row("SELECT MAX(ts) FROM attempts WHERE pack=?1 AND card=?2 AND lang=?3",params![p.id,c.id,e.lang],|r|r.get(0)).map_err(internal)?;
 // Preserve newer online progress. Older offline events still count in history.
 if last.is_none_or(|last|last<ts){
  let (level,due)=mastery(&tx,&p.id,&c.id,&e.lang)?;
  let (level,due)=schedule(level,due,ts,e.mistakes==0,e.skip);
  tx.execute("INSERT INTO mastery VALUES(?,?,?,?,?) ON CONFLICT(pack,card,lang) DO UPDATE SET level=excluded.level,due=excluded.due",params![p.id,c.id,e.lang,level,due]).map_err(internal)?;
 }
 if let Some(concept)=&c.concept{
  let skill=c.learning_skill();
  let mut latest=None;
  // Stable concept IDs may appear across multiple packs. Avoid overwriting a
  // newer assessment of this same skill with an older offline answer.
  for pack in packs{for card in &pack.cards{if card.concept.as_ref()==Some(concept)&&card.learning_skill()==skill{
   let last:Option<i64>=tx.query_row("SELECT MAX(ts) FROM attempts WHERE pack=?1 AND card=?2 AND lang=?3",params![pack.id,card.id,e.lang],|r|r.get(0)).map_err(internal)?;
   latest=latest.max(last);
  }}}
  if latest.is_none_or(|last|last<ts){
   let (level,due)=concept_level(&tx,concept,&e.lang,skill)?;
   let (level,due)=schedule(level,due,ts,e.mistakes==0,e.skip);
   tx.execute("INSERT INTO concept_mastery VALUES(?,?,?,?,?) ON CONFLICT(concept,lang,skill) DO UPDATE SET level=excluded.level,due=excluded.due",params![concept,e.lang,skill,level,due]).map_err(internal)?;
  }
 }
 tx.execute("INSERT INTO attempts VALUES(?,?,?,?,?,?,?)",params![ts,p.id,c.id,e.lang,points,0,e.mistakes]).map_err(internal)?;
 if !e.skip{tx.execute("INSERT INTO completed_days(ts) VALUES(?)",[ts]).map_err(internal)?;}
 tx.execute("INSERT INTO offline_receipts VALUES(?,?,?)",params![e.id,hash,points]).map_err(internal)?;
 tx.commit().map_err(internal)?;
 Ok(json!({"id":e.id,"status":"accepted","points":points}))
}
async fn offline_sync(State(a):State<Shared>,h:HeaderMap,Json(mut v):Json<OfflineSync>)->Api{
 {let mut auth=a.auth.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;session(&a,&mut auth,&h)?;}
 if v.events.len()>100{return Err(StatusCode::BAD_REQUEST)}
 v.events.sort_by_key(|e|e.ts);
 let catalog=a.packs.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;
 let mut db=a.db.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;
 let t=now() as i64;let mut results=vec![];
 for event in &v.events{results.push(sync_attempt(&mut db,&catalog,event,t)?);}
 Ok(Json(json!({"results":results})))
}
#[tokio::main]
async fn main()->Result<(),Box<dyn std::error::Error>>{
    if std::env::args().nth(1).as_deref()==Some("qr"){
        let user=required_env("BABEL_USER")?;
        let secret=required_env("BABEL_TOTP_SECRET")?;
        let bytes=Secret::Encoded(secret.clone()).to_bytes()?;
        TOTP::new(Algorithm::SHA1,6,0,30,bytes)?;
        print_enrollment(&user,&secret)?;return Ok(());
    }
    if std::env::args().nth(1).as_deref()==Some("setup"){
        use std::io::Read;let mut password=String::new();std::io::stdin().read_to_string(&mut password)?;
        let password=password.trim_end_matches(['\r','\n']);if password.len()<12{return Err("password must be at least 12 bytes".into());}
        let salt=SaltString::generate(&mut OsRng);let hash=Argon2::default().hash_password(password.as_bytes(),&salt).map_err(|e|e.to_string())?;
        let mut secret=[0u8;20];OsRng.fill_bytes(&mut secret);
        let secret=match Secret::Raw(secret.to_vec()).to_encoded() { Secret::Encoded(s)=>s, _=>unreachable!() };
        let user=std::env::args().nth(2).unwrap_or_else(||"admin".into());
        print_enrollment(&user,&secret)?;
        println!("BABEL_PASSWORD_HASH={hash}\nBABEL_TOTP_SECRET={secret}");return Ok(());
    }
    let user=required_env("BABEL_USER")?;let hash=required_env("BABEL_PASSWORD_HASH")?;PasswordHash::new(&hash).map_err(|_|"Configuration error: BABEL_PASSWORD_HASH is not a valid password hash")?;
    let secret=Secret::Encoded(required_env("BABEL_TOTP_SECRET")?).to_bytes().map_err(|_|"Configuration error: BABEL_TOTP_SECRET is not valid Base32")?;
    let totp=TOTP::new(Algorithm::SHA1,6,0,30,secret)?;
    std::fs::create_dir_all("/data/packs")?;std::fs::create_dir_all("/data/audio")?;
    let db=Connection::open("/data/babelfish.sqlite")?;
    db.execute_batch(DB_SCHEMA)?;
    db.execute("INSERT OR IGNORE INTO mastery(pack,card,lang,level,due) SELECT pack,card,lang,0,0 FROM attempts GROUP BY pack,card,lang",[])?;
    let mut packs=vec![];for (name,src) in [("starter.babel",include_str!("../../packs/starter.babel")),("writing.babel",include_str!("../../packs/writing.babel")),("glyphs.babel",include_str!("../../packs/glyphs.babel")),("numbers-native.babel",include_str!("../../packs/numbers-native.babel")),("numbers-sino.babel",include_str!("../../packs/numbers-sino.babel")),("restaurant.babel",include_str!("../../packs/restaurant.babel")),("water.babel",include_str!("../../packs/water.babel")),("thai-syllables.babel",include_str!("../../packs/thai-syllables.babel")),("chinese-restaurant.babel",include_str!("../../packs/chinese-restaurant.babel")),("japanese-menu.babel",include_str!("../../packs/japanese-menu.babel")),("korean-numbers-context.babel",include_str!("../../packs/korean-numbers-context.babel")),("thai-numbers.babel",include_str!("../../packs/thai-numbers.babel")),("chinese-numbers.babel",include_str!("../../packs/chinese-numbers.babel")),("japanese-numbers.babel",include_str!("../../packs/japanese-numbers.babel")),("korean-counting.babel",include_str!("../../packs/korean-counting.babel"))]{let p=std::path::Path::new("/data/packs").join(name);if !p.exists(){std::fs::write(p,src)?;}}
    let mut paths=std::fs::read_dir("/data/packs")?.collect::<Result<Vec<_>,_>>()?;paths.sort_by_key(|e|e.path());
    for e in paths {if e.path().extension().and_then(|x|x.to_str())==Some("babel"){packs.push(babelfish::parse(&std::fs::read_to_string(e.path())?)?);}}
    let a=Arc::new(App{db:Mutex::new(db),packs:Mutex::new(packs),user,hash,totp,auth:Mutex::new(Auth::default()),secure:std::env::var("BABEL_INSECURE_LOCAL").as_deref()!=Ok("1")});
    let app=Router::new().route("/api/studio",get(studio_list)).route("/api/studio/source/{id}",get(studio_source)).route("/api/studio/validate",post(studio_validate)).route("/api/studio/subtitles",post(studio_subtitles)).route("/api/studio/save",post(studio_save)).route("/api/studio/media/{ext}",post(studio_media)).route("/api/studio/media/catalog",get(studio_media_catalog)).route("/api/studio/media/metadata",post(studio_media_metadata)).route("/api/studio/audio",post(studio_audio)).route("/api/studio/preview",get(studio_preview)).route("/studio",get(||async{Html(include_str!("../../web/studio.html"))})).route_layer(axum::middleware::from_fn(studio_origin)).route("/",get(||async{Html(include_str!("../../web/index.html"))})).route("/manifest.webmanifest",get(||async{([(header::CONTENT_TYPE,"application/manifest+json")],include_str!("../../web/manifest.webmanifest"))})).route("/app-icon.svg",get(||async{([(header::CONTENT_TYPE,"image/svg+xml")],include_str!("../../web/app-icon.svg"))})).route("/sw.js",get(||async{([(header::CONTENT_TYPE,"application/javascript"),(header::CACHE_CONTROL,"no-cache")],include_str!("../../web/sw.js"))})).route("/health",get(||async{"ok"})).route("/api/login",post(login)).route("/api/login/verify",post(verify_code)).route("/api/logout",post(logout)).route("/api/library",get(library)).route("/api/progress",get(progress)).route("/api/offline/pack",post(offline_pack)).route("/api/offline/sync",post(offline_sync)).route("/api/offline/audio/{p}/{c}/{lang}",get(offline_audio)).route("/offline",get(||async{Html(include_str!("../../web/offline.html"))})).route("/api/ime/zhuyin",post(zhuyin_candidates)).route("/api/ime/kana",post(kana_candidates)).route("/api/progress/goal",post(save_daily_goal)).route("/api/start",post(start)).route("/api/review",post(global_review)).route("/api/action",post(action)).route("/api/image/{p}/{c}",get(image)).route("/api/audio/{p}/{c}",get(audio)).with_state(a);
    let listener=tokio::net::TcpListener::bind("0.0.0.0:8080").await?;axum::serve(listener,app).await?;Ok(())
}

#[cfg(test)] mod review_tests {use super::*;#[test] fn spaced(){assert_eq!(schedule(-1,0,0,true,false),(1,86400));assert_eq!(schedule(1,86400,10,true,false),(1,86400));assert_eq!(schedule(1,86400,86400,true,false),(2,345600));assert_eq!(schedule(3,0,10,false,false),(2,610));}#[test] fn series(){assert_eq!(streak(&[4,5,6].into_iter().collect(),7),3);assert_eq!(streak(&[4,5,6].into_iter().collect(),8),0);}}

#[cfg(test)]
#[path = "tests/learning.rs"]
mod learning_tests;
