use babelfish::{parse, matches, record, speak, Score, Pack, LANGS};
use gtk4 as gtk;
use gtk::prelude::*;
use std::{cell::RefCell, rc::Rc, path::PathBuf};
use unicode_segmentation::UnicodeSegmentation;

const NAMES: [&str;4] = ["中文", "日本語", "한국어", "ภาษาไทย"];
struct Session { pack: Pack, root: PathBuf, lang: String, cards: Vec<usize>, pos: usize, score: Score, total: u32 }
fn main() -> gtk::glib::ExitCode {
    let app=gtk::Application::builder().application_id("org.babelfish.Practice").build();
    app.connect_activate(|app| {
        let w=gtk::ApplicationWindow::builder().application(app).title("Babelfish").default_width(760).default_height(650).build();
        home(&w); w.present();
    });
    app.run()
}
fn button(text:&str, parent:&gtk::Box) -> gtk::Button {
    let b=gtk::Button::with_label(text); parent.append(&b); b
}
fn home(w:&gtk::ApplicationWindow) {
    let panel=gtk::Box::new(gtk::Orientation::Vertical,16);
    panel.set_margin_top(32); panel.set_margin_bottom(32); panel.set_margin_start(32); panel.set_margin_end(32);
    let title=gtk::Label::new(Some("Babelfish")); title.add_css_class("title-1"); panel.append(&title);
    let packs=gtk::DropDown::from_strings(&["starter.babel","writing.babel"]); panel.append(&packs);
    let status=gtk::Label::new(None); panel.append(&status);
    for (i,lang) in LANGS.iter().enumerate() {
        let b=button(NAMES[i],&panel);
        let w=w.clone(); let packs=packs.clone(); let status=status.clone(); let lang=lang.to_string();
        b.connect_clicked(move |_| {
            let path=PathBuf::from("packs").join(if packs.selected()==1 {"writing.babel"} else {"starter.babel"});
            match std::fs::read_to_string(&path).map_err(|e|e.to_string()).and_then(|s|parse(&s)) {
                Ok(pack)=>{
                    let cards:Vec<_>=pack.cards.iter().enumerate().filter(|(_,c)|c.answers.contains_key(&lang)).map(|(i,_)|i).collect();
                    if cards.is_empty(){status.set_text("∅");return;}
                    let state=Session{pack,root:path.parent().unwrap().into(),lang:lang.clone(),cards,pos:0,score:Score::default(),total:0};
                    practice(&w,Rc::new(RefCell::new(state)));
                }, Err(e)=>status.set_text(&e)
            }
        });
    }
    let import=button("＋ .babel",&panel);
    let w2=w.clone(); let status2=status.clone();
    import.connect_clicked(move |_| {
        let dialog=gtk::FileChooserNative::builder().title("Babelfish").transient_for(&w2).action(gtk::FileChooserAction::Open).build();
        let w=w2.clone(); let status=status2.clone();
        dialog.connect_response(move |d,r| {
            if r==gtk::ResponseType::Accept {
                if let Some(path)=d.file().and_then(|f|f.path()) {
                    match std::fs::read_to_string(&path).map_err(|e|e.to_string()).and_then(|s|parse(&s)) {
                        Ok(pack)=>choose_language(&w,path,pack),
                        Err(e)=>status.set_text(&e)
                    }
                }
            }
            d.destroy();
        }); dialog.show();
    });
    if let Ok(data)=std::fs::read_to_string(babelfish::progress_path()) {
        for (i,lang) in LANGS.iter().enumerate() {
            let rows:Vec<_>=data.lines().map(|l|l.split('\t').collect::<Vec<_>>()).filter(|f|f.len()==7 && f[3]==*lang).collect();
            let xp:u64=rows.iter().filter_map(|f|f[4].parse::<u64>().ok()).sum();
            panel.append(&gtk::Label::new(Some(&format!("{} · {} · {} XP",NAMES[i],rows.len(),xp))));
        }
    }
    w.set_child(Some(&panel));
}
fn choose_language(w:&gtk::ApplicationWindow,path:PathBuf,pack:Pack) {
    let panel=gtk::Box::new(gtk::Orientation::Vertical,12);
    let pack=Rc::new(pack);
    for (i,lang) in LANGS.iter().enumerate() {
        if !pack.cards.iter().any(|c|c.answers.contains_key(*lang)){continue;}
        let b=button(NAMES[i],&panel); let w=w.clone();let path=path.clone();let pack=pack.clone();let lang=lang.to_string();
        b.connect_clicked(move |_| {
            let cards=pack.cards.iter().enumerate().filter(|(_,c)|c.answers.contains_key(&lang)).map(|(i,_)|i).collect();
            practice(&w,Rc::new(RefCell::new(Session{pack:(*pack).clone(),root:path.parent().unwrap_or(std::path::Path::new(".")).into(),lang:lang.clone(),cards,pos:0,score:Score::default(),total:0})));
        });
    }
    let back=button("⌂",&panel);let win=w.clone();back.connect_clicked(move |_|home(&win));w.set_child(Some(&panel));
}
fn practice(w:&gtk::ApplicationWindow,s:Rc<RefCell<Session>>) {
    let p=gtk::Box::new(gtk::Orientation::Vertical,14);
    p.set_margin_top(24);p.set_margin_bottom(24);p.set_margin_start(24);p.set_margin_end(24);
    let back=button("⌂",&p);let win=w.clone();back.connect_clicked(move |_|home(&win));
    let state=s.borrow();
    if state.pos==state.cards.len() {
        p.append(&gtk::Label::new(Some(&format!("✓ {} / {} · {} XP",state.pos,state.cards.len(),state.total))));
        w.set_child(Some(&p));return;
    }
    let card=&state.pack.cards[state.cards[state.pos]];
    let lang=state.lang.clone();let answer=card.answers[&lang][0].clone();
    let kind=card.kind.clone();
    let header=gtk::Label::new(Some(&format!("{} · {} / {}",NAMES[LANGS.iter().position(|l|*l==lang.as_str()).unwrap()],state.pos+1,state.cards.len())));
    p.append(&header);
    let progress=gtk::ProgressBar::new();progress.set_fraction(state.pos as f64/state.cards.len() as f64);p.append(&progress);
    if kind=="production" {
        if let Some(image)=&card.image {
            let pic=gtk::Picture::for_filename(state.root.join(image));pic.set_size_request(-1,180);pic.set_can_shrink(true);p.append(&pic);
        }
        let context=gtk::Label::new(Some(&card.context));context.set_markup(&format!("<span size=\"48000\">{}</span>",gtk::glib::markup_escape_text(&card.context)));p.append(&context);
    } else {p.append(&gtk::Label::new(Some("🔊 → ✎")));}
    let entry=gtk::Entry::new();entry.add_css_class("title-1");p.append(&entry);
    let feedback=gtk::Label::new(None);feedback.set_wrap(true);p.append(&feedback);
    let score_label=gtk::Label::new(Some("10 XP"));p.append(&score_label);
    let speed=gtk::Scale::with_range(gtk::Orientation::Horizontal,80.,220.,10.);speed.set_value(160.);speed.set_draw_value(true);p.append(&speed);
    let hints=gtk::Box::new(gtk::Orientation::Horizontal,6);hints.set_homogeneous(true);p.append(&hints);
    for (i,other) in LANGS.iter().enumerate() {
        if *other==lang.as_str(){continue;}
        if let Some(values)=card.answers.get(*other) {
            let b=button(&format!("{} −3",NAMES[i]),&hints);let text=values[0].clone();let s=s.clone();let f=feedback.clone();let label=score_label.clone();
            b.connect_clicked(move |_|{let mut st=s.borrow_mut();st.score.hint(other,3);f.set_text(&text);label.set_text(&format!("{} XP",st.score.points()));});
        }
    }
    drop(state);
    let audio=button(if kind=="production" {"🔊 −1"} else {"🔊"},&hints);
    let busy=Rc::new(std::cell::Cell::new(false));
    {let s=s.clone();let f=feedback.clone();let label=score_label.clone();let a=answer.clone();let l=lang.clone();let free=kind!="production";let busy=busy.clone();
    audio.connect_clicked(move |b| {
        if busy.replace(true){return;}
        b.set_sensitive(false);
        let (tx,rx)=std::sync::mpsc::channel();let a=a.clone();let l=l.clone();let rate=speed.value() as u32;
        std::thread::spawn(move ||{let _=tx.send(speak(&l,&a,rate));});
        let s=s.clone();let f=f.clone();let label=label.clone();let b=b.clone();let busy=busy.clone();
        gtk::glib::timeout_add_local(std::time::Duration::from_millis(50),move ||{
            match rx.try_recv(){
                Ok(result)=>{if result.is_ok(){let mut st=s.borrow_mut();st.score.hint("audio",if free{0}else{1});label.set_text(&format!("{} XP",st.score.points()));}else{f.set_text("🔇");}},
                Err(std::sync::mpsc::TryRecvError::Empty)=>return gtk::glib::ControlFlow::Continue,
                Err(_)=>f.set_text("🔇"),
            }
            busy.set(false);b.set_sensitive(true);gtk::glib::ControlFlow::Break
        });
    });}
    let first=button("1 −2",&hints);
    {let s=s.clone();let f=feedback.clone();let label=score_label.clone();let a=answer.clone();first.connect_clicked(move |_|{let mut st=s.borrow_mut();st.score.hint("first",2);f.set_text(a.graphemes(true).next().unwrap_or(""));label.set_text(&format!("{} XP",st.score.points()));});}
    let verify=button("✓",&p);verify.add_css_class("suggested-action");
    let skip=button("→",&p);
    let next=button("»",&p);next.set_sensitive(false);
    let done=Rc::new(std::cell::Cell::new(false));
    for (b,abandon) in [(verify.clone(),false),(skip.clone(),true)] {
        let s=s.clone();let e=entry.clone();let f=feedback.clone();let label=score_label.clone();let next=next.clone();let verify=verify.clone();let skip=skip.clone();let hints=hints.clone();let done=done.clone();let busy=busy.clone();
        b.connect_clicked(move |_|{
            if done.get()||busy.get(){return;}
            let mut st=s.borrow_mut();let idx=st.cards[st.pos];
            if !abandon && e.text().trim().is_empty(){return;}
            if !abandon && !matches(e.text().as_str(),&st.pack.cards[idx].answers[&st.lang]) {
                st.score.mistakes=st.score.mistakes.saturating_add(1);f.set_text("×");label.set_text(&format!("{} XP",st.score.points()));return;
            }
            let points=if abandon{0}else{st.score.points()};
            if let Err(err)=record(&st.pack.id,&st.pack.cards[idx].id,&st.lang,points,&st.score){f.set_text(&format!("⚠ {err}"));return;}
            st.total+=points;done.set(true);f.set_text(&format!("{} · {} XP",st.pack.cards[idx].answers[&st.lang][0],points));
            e.set_editable(false);verify.set_sensitive(false);skip.set_sensitive(false);hints.set_sensitive(false);next.set_sensitive(true);
        });
    }
    {let verify=verify.clone();entry.connect_activate(move |_|verify.emit_clicked());}
    {let w=w.clone();let s=s.clone();next.connect_clicked(move |_|{{let mut st=s.borrow_mut();st.pos+=1;st.score=Score::default();}practice(&w,s.clone());});}
    let scroll=gtk::ScrolledWindow::builder().child(&p).build();w.set_child(Some(&scroll));entry.grab_focus();
}
