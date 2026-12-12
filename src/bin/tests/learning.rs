use super::*;

fn fixture() -> (Shared, HeaderMap) {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(DB_SCHEMA).unwrap();
    let pack = babelfish::parse("@babel 1\n@id regression\n[discover]\nkind: discovery\nconcept: food.water\ncontext: 💧\nko: 물\n[recall]\nkind: production\nconcept: food.water\ncontext: 💧\nko: 물\nzh-TW: 水\n[tea]\nkind: production\ncontext: 🍵\nko: 차\nzh-TW: 茶\n").unwrap();
    let a = Arc::new(App { db: Mutex::new(db), packs: Mutex::new(vec![pack]), user: "test".into(), hash: "test".into(), totp: TOTP::new(Algorithm::SHA1,6,0,30,vec![42;20]).unwrap(), auth: Mutex::new(Auth::default()), secure: false });
    let id = token();
    a.db.lock().unwrap().execute("INSERT INTO sessions VALUES(?1,?2,?3)", params![digest(&id), (now()+3600) as i64, credential_epoch(&a)]).unwrap();
    let mut headers = HeaderMap::new();
    headers.insert(header::COOKIE, format!("babel_session={id}").parse().unwrap());
    (a, headers)
}
async fn begin(a: &Shared,h: &HeaderMap,after: Option<usize>, learn:bool, review:bool)->Value {
    start(State(a.clone()),h.clone(),Json(Start{pack:0,lang:"ko".into(),after,learn,review,adaptive:false})).await.unwrap().0
}
async fn act(a:&Shared,h:&HeaderMap,kind:&str,value:Option<&str>)->Api {
    action(State(a.clone()),h.clone(),Json(Action{kind:kind.into(),value:value.map(str::to_owned)})).await
}
fn count(a:&Shared,table:&str)->i64 {
    a.db.lock().unwrap().query_row(&format!("SELECT COUNT(*) FROM {table}"),[],|r|r.get(0)).unwrap()
}
#[tokio::test]
async fn discovery_then_recall() {
    let (a,h)=fixture();
    let v=begin(&a,&h,None,true,false).await;
    assert_eq!(v["study"]["only"],true);
    let v=act(&a,&h,"hint",Some("zh-TW")).await.unwrap().0;
    assert_eq!(v["study_required"],true);
    let v=act(&a,&h,"study_done",None).await.unwrap().0;
    assert_eq!(v["discovery_done"],true);
    assert_eq!(count(&a,"attempts"),0);
    assert_eq!(count(&a,"mastery"),0);
    assert_eq!(count(&a,"completed_days"),0);
    let v=begin(&a,&h,Some(0),true,false).await;
    assert_eq!(v["card"],1);
    assert!(v["study"].is_null());
    let v=act(&a,&h,"answer",Some("물")).await.unwrap().0;
    assert_eq!(v["awarded"],10);
    assert_eq!(v["mastery"],1);
    assert_eq!(count(&a,"attempts"),1);
    assert_eq!(count(&a,"concept_mastery"),1);
    assert_eq!(act(&a,&h,"answer",Some("물")).await.unwrap_err(),StatusCode::CONFLICT);
}
#[tokio::test]
async fn guided_card_recovers_from_premature_action() {
    let (a,h)=fixture();
    let v=begin(&a,&h,Some(1),true,false).await;
    assert_eq!(v["study"]["only"],false);
    assert_eq!(act(&a,&h,"answer",Some("차")).await.unwrap().0["study_required"],true);
    assert_eq!(count(&a,"attempts"),0);
    assert_eq!(act(&a,&h,"study_done",None).await.unwrap().0["score"],10);
    assert_eq!(act(&a,&h,"answer",Some(" ")).await.unwrap_err(),StatusCode::BAD_REQUEST);
    assert_eq!(act(&a,&h,"hint",Some("zh-TW")).await.unwrap().0["score"],7);
    assert_eq!(act(&a,&h,"hint",Some("zh-TW")).await.unwrap().0["score"],7);
    assert_eq!(act(&a,&h,"answer",Some("차")).await.unwrap().0["awarded"],7);
    assert_eq!(count(&a,"attempts"),1);
}
#[tokio::test]
async fn mixed_review_excludes_discovery_and_advances_only_after_completion() {
    let (a,h)=fixture();
    {let db=a.db.lock().unwrap();for (card,lang,due) in [("discover","ko",0),("recall","ko",1),("tea","zh-TW",2)] {
        db.execute("INSERT INTO mastery VALUES('regression',?1,?2,0,?3)",params![card,lang,due]).unwrap();
    }}
    let v=begin(&a,&h,None,false,true).await;
    assert_eq!(v["card"],1);
    let v=global_review(State(a.clone()),h.clone(),Json(GlobalReview{restart:true,focus:None})).await.unwrap().0;
    assert_eq!(v["lang"],"ko");assert_eq!(v["card"],1);assert_eq!(v["length"],2);
    let v=global_review(State(a.clone()),h.clone(),Json(GlobalReview{restart:false,focus:None})).await.unwrap().0;
    assert_eq!(v["card"],1);
    act(&a,&h,"answer",Some("물")).await.unwrap();
    let v=global_review(State(a.clone()),h.clone(),Json(GlobalReview{restart:false,focus:None})).await.unwrap().0;
    assert_eq!(v["lang"],"zh-TW");assert_eq!(v["card"],2);
    act(&a,&h,"answer",Some("茶")).await.unwrap();
    assert_eq!(global_review(State(a.clone()),h.clone(),Json(GlobalReview{restart:false,focus:None})).await.unwrap().0["end"],true);
}

#[tokio::test]
async fn adaptive_resume_after_server_session_loss(){
 let(a,h)=fixture();
 let begin=||Start{pack:0,lang:"ko".into(),after:None,learn:true,review:false,adaptive:true};
 let v=start(State(a.clone()),h.clone(),Json(begin())).await.unwrap().0;
 assert_eq!(v["card"],0);
 act(&a,&h,"study_done",None).await.unwrap();
 a.auth.lock().unwrap().sessions.clear();
 let v=start(State(a.clone()),h.clone(),Json(begin())).await.unwrap().0;
 assert_eq!(v["card"],1);
 assert!(v["study"].is_null());
 act(&a,&h,"answer",Some("물")).await.unwrap();
 let v=start(State(a.clone()),h.clone(),Json(begin())).await.unwrap().0;
 assert_eq!(v["card"],2);
 assert_eq!(v["study"]["only"],false);
 act(&a,&h,"study_done",None).await.unwrap();
 act(&a,&h,"answer",Some("차")).await.unwrap();
 assert_eq!(start(State(a.clone()),h.clone(),Json(begin())).await.unwrap().0["end"],true);
 assert_eq!(count(&a,"learning_sessions"),0);
}
#[test]
fn adaptive_limits_new_concepts(){
 let (a,_)=fixture();let mut src="@babel 1\n@id limit\n".to_owned();
 for i in 0..8{src+=&format!("[c{i}]\nkind: production\ncontext: 💧\nko: 물\n");}
 let p=babelfish::parse(&src).unwrap();let db=a.db.lock().unwrap();
 assert_eq!(learning_queue(&db,&p,"ko",0).unwrap().len(),4);
}

#[tokio::test]
async fn dashboard_counts_only_available_scored_cards_and_unique_concepts(){
 let(a,h)=fixture();
 {let db=a.db.lock().unwrap();
 db.execute("INSERT INTO mastery VALUES('regression','discover','ko',3,0)",[]).unwrap();
 db.execute("INSERT INTO mastery VALUES('regression','recall','ko',3,0)",[]).unwrap();
 db.execute("INSERT INTO concept_mastery VALUES('food.water','ko','writing',3,0)",[]).unwrap();
 }
 let v=progress(State(a.clone()),h.clone()).await.unwrap().0;
 let ko=v["languages"].as_array().unwrap().iter().find(|x|x["lang"]=="ko").unwrap();
 assert_eq!(ko["cards"]["total"],2);
 assert_eq!(ko["cards"]["studied"],1);
 assert_eq!(ko["cards"]["acquired"],1);
 assert_eq!(ko["cards"]["due"],1);
 assert_eq!(ko["concepts"].as_array().unwrap().len(),1);
 assert_eq!(ko["known_concepts"],1);
 assert_eq!(ko["attempts"],0);
 let zh=v["languages"].as_array().unwrap().iter().find(|x|x["lang"]=="zh-TW").unwrap();
 assert_eq!(zh["cards"]["studied"],0);
 assert_eq!(zh["known_concepts"],0);
 assert_eq!(progress(State(a),HeaderMap::new()).await.unwrap_err(),StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn focused_practice_filters_and_prioritizes(){
 let(a,h)=fixture();
 {let db=a.db.lock().unwrap();
 for (card,lang,level,due) in [("discover","ko",0,0),("recall","ko",1,0),("tea","ko",0,9999999999i64),("recall","zh-TW",0,0)]{
 db.execute("INSERT INTO mastery VALUES('regression',?1,?2,?3,?4)",params![card,lang,level,due]).unwrap();
 }}
 let v=global_review(State(a.clone()),h.clone(),Json(GlobalReview{restart:true,focus:Some(Focus{lang:"ko".into(),skill:"writing".into()})})).await.unwrap().0;
 assert_eq!(v["length"],2);assert_eq!(v["card"],1);assert_eq!(v["lang"],"ko");
 act(&a,&h,"answer",Some("물")).await.unwrap();
 let v=global_review(State(a.clone()),h.clone(),Json(GlobalReview{restart:false,focus:None})).await.unwrap().0;
 assert_eq!(v["card"],2);
 let db=a.db.lock().unwrap();let packs=a.packs.lock().unwrap();
 assert!(focus_queue(&db,&packs,&Focus{lang:"ja".into(),skill:"writing".into()},0).unwrap().is_empty());
 assert!(focus_queue(&db,&packs,&Focus{lang:"ko".into(),skill:"invalid".into()},0).is_err());
}

#[tokio::test]
async fn daily_goals_are_persistent_validated_and_language_specific(){
 let(a,h)=fixture();
 {let db=a.db.lock().unwrap();assert_eq!(daily_goal(&db,"ko").unwrap(),10);}
 let v=save_daily_goal(State(a.clone()),h.clone(),Json(DailyGoal{lang:"ko".into(),target:6})).await.unwrap().0;
 assert_eq!(v["target"],6);
 assert_eq!(save_daily_goal(State(a.clone()),h.clone(),Json(DailyGoal{lang:"ko".into(),target:0})).await.unwrap_err(),StatusCode::BAD_REQUEST);
 assert_eq!(save_daily_goal(State(a.clone()),h.clone(),Json(DailyGoal{lang:"xx".into(),target:10})).await.unwrap_err(),StatusCode::BAD_REQUEST);
 assert_eq!(save_daily_goal(State(a.clone()),HeaderMap::new(),Json(DailyGoal{lang:"ko".into(),target:12})).await.unwrap_err(),StatusCode::UNAUTHORIZED);
 let db=a.db.lock().unwrap();assert_eq!(daily_goal(&db,"ko").unwrap(),6);assert_eq!(daily_goal(&db,"ja").unwrap(),10);
}
#[test]
fn recent_activity_is_filtered_by_language_and_time(){
 let(a,_)=fixture();let t=1700000000i64;let db=a.db.lock().unwrap();
 for (ts,lang,points) in [(t-33*86400,"ko",10),(t-1,"ko",7),(t,"ko",0),(t,"ja",10),(t+1,"ko",10)]{
 db.execute("INSERT INTO attempts VALUES(?1,'regression','recall',?2,?3,0,0)",params![ts,lang,points]).unwrap();
 }
 let rows=activity_history(&db,"ko",t).unwrap();assert_eq!(rows.len(),2);assert_eq!(rows[0]["xp"],7);assert_eq!(rows[1]["xp"],0);
}

#[test]
fn offline_sync_validates_and_deduplicates(){
 let(a,_)=fixture();let packs=a.packs.lock().unwrap();let mut db=a.db.lock().unwrap();
 let c=&packs[0].cards[1];
 let mut e=OfflineAttempt{id:"12345678-1234-1234-1234-123456789abc".into(),pack:"regression".into(),card:c.id.clone(),lang:"ko".into(),revision:offline_revision(c,"ko"),answer:"물".into(),skip:false,mistakes:0,ts:1000};
 assert_eq!(sync_attempt(&mut db,&packs,&e,1000).unwrap()["status"],"accepted");
 assert_eq!(sync_attempt(&mut db,&packs,&e,1000).unwrap()["status"],"duplicate");
 e.answer="차".into();assert_eq!(sync_attempt(&mut db,&packs,&e,1000).unwrap()["reason"],"id_conflict");
 e.id="22345678-1234-1234-1234-123456789abc".into();assert_eq!(sync_attempt(&mut db,&packs,&e,1000).unwrap()["reason"],"wrong_answer");
 e.answer="물".into();e.ts=999;e.mistakes=2;assert_eq!(sync_attempt(&mut db,&packs,&e,1000).unwrap()["status"],"accepted");
 assert_eq!(mastery(&db,"regression",&c.id,"ko").unwrap().0,1);
 let count:i64=db.query_row("SELECT COUNT(*) FROM attempts",[],|r|r.get(0)).unwrap();assert_eq!(count,2);
}
