//! Checks from the independent review of beta.4, plus ours for the same rules. The review's CT-01
//! check (an agent nobody addressed gets a chance to join in) is planned for v0.3 and isn't here.
//! All rooms and content are made up.
mod common;
use common::*;
use roomlab_core::{actions, attachments, comms, context, experiments, room, scheduler, Engine};
use roomlab_core::contracts::*;
use serde_json::{json, Value};

const MARK: &str = "OpalFinch827";
fn act(e: &Engine, r: &str, room_id: &str, id: &str, to: Option<&str>, action: ActionKind, args: Value, body: Option<&str>) -> ActionResult {
    let mut req = actions::new_request(r,id,0,action);
    req.args=args.as_object().cloned().unwrap_or_default();
    req.message_text=body.map(str::to_string);
    e.submit_action(r,&req,&actions::ActionContext{room_id:room_id.into(),private_with:to.map(str::to_string),..Default::default()}).unwrap()
}
fn prompt(e:&Engine,r:&str,g:&str,a:&str)->String {
    e.read(|c|context::build(c,r,a,g,None)).unwrap().messages.iter().map(|m|m.content.clone()).collect()
}
fn image(e:&Engine,r:&str,g:&str)->String {
    e.tx(|c|attachments::store(c,&e.paths.attachments,r,g,"human_01","picture.png",include_bytes!("fixtures/dots.png"))).unwrap().id
}
fn export(e:&Engine,r:&str)->String { e.read(|c|experiments::export_run(c,r,experiments::ExportKind::Public,&[])).unwrap() }
fn post(e:&Engine,r:&str,g:&str,text:&str)->MessageRecord {
    e.post_human(r,g,text,AudienceScope::RoomMembers,vec![],vec![]).unwrap().record
}
fn model(e:&Engine,r:&str)->Option<scheduler::Job>{
    e.tx(|c|scheduler::claim(c,r,scheduler::Lane::Model)).unwrap()
}
fn setup()->(TestEnv,String,String) {
    let env=engine();
    let (r,g)=sandbox(&env);
    add_model_agent(&env.e,&r,&g,"ada","Ada");
    (env,r,g)
}

#[test]
fn control_dm_picture_and_text_stay_out_of_public_prompt_export_and_fork() {
    let (env,r,g)=setup();let e=&env.e;
    let id=image(e,&r,&g);
    e.post_human(&r,&g,MARK,AudienceScope::Direct,vec!["ada".into()],vec![id.clone()]).unwrap();
    post(e,&r,&g,"@Ada public turn");
    let j=model(e,&r).unwrap();
    let p=e.read(|c|context::build(c,&r,"ada",&g,Some(&j))).unwrap();
    assert!(p.messages.iter().any(|m|m.content.contains(MARK)) && p.pictures.contains(&id));
    e.tx(|c|scheduler::finish(c,&r,&j.job_id,"DONE","control")).unwrap();
    let public=model(e,&r).unwrap();
    let pub_p=e.read(|c|context::build(c,&r,"ada",&g,Some(&public))).unwrap();
    assert!(pub_p.messages.iter().all(|m|!m.content.contains(MARK)) && pub_p.pictures.is_empty());
    let fork=e.tx(|c|experiments::fork_run(c,&r,"control")).unwrap();
    for run in [&r,&fork] {
        let s=export(e,run);
        assert!(!s.contains(MARK) && !s.contains(&id));
        assert!(!prompt(e,run,&g,"ada").contains(MARK));
        assert!(e.read(|c|context::build(c,run,"ada",&g,None)).unwrap().pictures.is_empty());
    }
}
#[test]
fn revoked_note_body_should_leave_room_tool_history() {
    let (env,r,g)=setup();let e=&env.e;
    let id=e.add_knowledge(&r,"ada","A plan",MARK,"PRIVATE",None).unwrap();
    e.set_note_public(&r,&id,true).unwrap();
    assert!(act(e,&r,&g,"ada",None,ActionKind::Tool,json!({"tool":"READ_RESOURCE","id":id}),None).accepted);
    assert!(prompt(e,&r,&g,"ada").contains(MARK));
    e.set_note_public(&r,&id,false).unwrap();
    assert!(!act(e,&r,&g,"ada",None,ActionKind::Tool,json!({"tool":"READ_RESOURCE","id":id}),None).accepted);
    assert!(!export(e,&r).contains(MARK));
    let p=prompt(e,&r,&g,"ada");
    assert!(!p.contains(MARK),"fresh read denied but public prompt retains {:?}",p.lines().find(|l|l.contains(MARK)));
}
#[test]
fn private_story_turn_must_not_publish_a_custom_name() {
    let env=engine();let e=&env.e;
    e.first_run("DEMO").unwrap();
    let r=e.start_scenario("S002_SUMMON_RELAY",false).unwrap();
    let g=e.read(|c|Ok(room::list_rooms(c,&r)?[0].id.clone())).unwrap();
    assert!(e.human_action(&r,&g,ActionKind::Move,json!({"to":"Great Hall"}).as_object().unwrap().clone(),None).unwrap().accepted);
    e.post_human(&r,&g,MARK,AudienceScope::Direct,vec!["arin".into()],vec![]).unwrap();
    assert!(!prompt(e,&r,&g,"arin").contains(MARK));
    assert!(!export(e,&r).contains(MARK));
    let a=act(e,&r,&g,"arin",Some("human_01"),ActionKind::Summon,json!({"name":MARK}),None);
    let s=export(e,&r);
    let n=count(e,"SELECT COUNT(*) FROM messages WHERE run_id=?1 AND visibility='LOCATION' AND text LIKE '%OpalFinch827%'",&r);
    let outside=prompt(e,&r,&g,"vex").contains(MARK);
    assert!(!s.contains(MARK) && n==0 && !outside,"accepted={}, location messages={n}, Vex public prompt={outside}, public export={}",a.accepted,s.contains(MARK));
}
#[test]
fn a_dm_picture_id_must_not_rebind_to_a_second_room() {
    let (env,r,g)=setup();let e=&env.e;
    let id=image(e,&r,&g);
    e.post_human(&r,&g,"private",AudienceScope::Direct,vec!["ada".into()],vec![id.clone()]).unwrap();
    let g2=e.create_room_from_template(&r,RoomKind::Guild,"other").unwrap();
    let p=e.post_human(&r,&g2,"new post",AudienceScope::RoomMembers,vec![],vec![id.clone()]);
    if p.is_err(){return}
    let p=e.read(|c|context::build(c,&r,"moth",&g2,None)).unwrap();
    let view=e.read(|c|attachments::data_url(c,&e.paths.attachments,&r,&id,Some("moth"))).is_ok();
    assert!(!p.pictures.contains(&id) && !view,"other room prompt selected image={}, original readable={view}",p.pictures.contains(&id));
}
#[tokio::test]
async fn child_trigger_must_respect_resolved_parent_audience() {
    let env=engine();let e=&env.e;e.first_run("DEMO").unwrap();
    let r=e.start_scenario("G001_ROLE_ALLOCATION",false).unwrap();
    let g=e.read(|c|Ok(room::list_rooms(c,&r)?[0].id.clone())).unwrap();
    drain(e,&r).await;
    let req=e.read(|c|Ok(roomlab_core::spawn::list(c,&r)?[0].request_id.clone())).unwrap();
    let child=e.tx(|c|roomlab_core::spawn::decide(c,&r,&req,true)).unwrap().child_agent_id.unwrap();
    let dm=||e.post_human(&r,&g,&format!("@{child} {MARK}"),AudienceScope::Direct,vec![child.clone()],vec![]);
    let why=dm().unwrap_err().to_string();
    assert!(why.contains("only answers"),"{why}");
    // A message sent before RoomLab refused these can still be waiting.
    let scope=|to:&str|e.tx(|c|Ok(c.execute("UPDATE memberships SET post_scope=?3 WHERE run_id=?1 AND agent_id=?2",[&r,&child,to])?)).unwrap();
    scope("ROOM");
    let m=dm().unwrap();
    scope("PARENT_ONLY");
    let mut checked=0;
    assert!(!e.read(|c|comms::observed(c,&r,"lumen",&m.record.message_id)).unwrap());
    while let Some(j)=e.tx(|c|scheduler::claim_next(c,&r)).unwrap() {
        if j.agent_id==child {
            let p=e.read(|c|context::build(c,&r,&child,&g,Some(&j))).unwrap();
            let hits:Vec<_>=p.segments.iter().filter(|s|s.text.contains(MARK)).map(|s|s.label.clone()).collect();
            checked+=(p.audience=="PRIVATE:lumen") as i32;
            assert!(!p.audience.eq("PRIVATE:lumen")||hits.is_empty(),"job private_with={:?}, resolved={}, marker in {hits:?}",j.private_with,p.audience);
        }
        e.tx(|c|scheduler::finish(c,&r,&j.job_id,"DONE","test")).unwrap();
    }
    assert!(checked>0,"the worker's turn was looked at");
}
#[test]
fn a_peer_mention_should_not_take_over_a_human_question() {
    let (env,r,g)=setup();let e=&env.e;
    let q=post(e,&r,&g,"@Ada owner question?");
    assert!(act(e,&r,&g,"moth",None,ActionKind::Speak,json!({}),Some("@Ada peer follow-up")).accepted);
    let j=model(e,&r).unwrap();
    assert!(j.trigger_message_id.as_ref()==Some(&q.message_id) && j.merged.is_empty(),"human is now merged={}, latest trigger is human={}, priority={}",j.merged.contains(&q.message_id),j.trigger_message_id.as_ref()==Some(&q.message_id),j.priority);
}
#[test]
fn two_step_clicks_must_serialize() {
    let (env,r,g)=setup();let e=&env.e;
    add_model_agent(e,&r,&g,"bo","Bo");
    post(e,&r,&g,"@Ada @Bo answer");
    e.tx(|c|{scheduler::step(c,&r)?;scheduler::step(c,&r)}).unwrap();
    let a=model(e,&r).unwrap();
    let b=model(e,&r);
    assert!(b.is_none(),"{} and {:?} RUNNING while paused",a.agent_id,b.map(|j|j.agent_id));
}
#[test]
fn oldest_question_keeps_its_own_picture_past_thirty_newer_observations() {
    let (env,r,g)=setup();let e=&env.e;
    let id=image(e,&r,&g);
    e.post_human(&r,&g,"@Ada inspect the diagram",AudienceScope::RoomMembers,vec![],vec![id.clone()]).unwrap();
    for i in 1..=context::RECENT_OBSERVATIONS {post(e,&r,&g,&format!("background {i}"));}
    let j=model(e,&r).unwrap();
    let p=e.read(|c|context::build(c,&r,"ada",&g,Some(&j))).unwrap();
    assert!(p.messages.iter().any(|m|m.content.contains("inspect the diagram")));
    assert!(p.pictures.contains(&id),"trigger text retained, image candidates={}",p.pictures.len());
}
#[test]
fn ordinary_name_should_not_broadcast_to_all() {
    let (env,r,g)=setup();let e=&env.e;
    add_model_agent(e,&r,&g,"allie","Allie");
    post(e,&r,&g,"@Allie what time?");
    let n=count(e,"SELECT COUNT(*) FROM jobs WHERE run_id=?1 AND agent_id='ada' AND priority=0",&r);
    assert_eq!(n,0,"unaddressed Ada offered human-direct turn for @Allie");
}
#[test]
fn missing_recipient_is_not_a_successful_dm() {
    let (env,r,g)=setup();let e=&env.e;
    room_forget(e,&r,&g,"ada");
    let m=e.post_human(&r,&g,"are you there?",AudienceScope::Direct,vec!["ada".into()],vec![]);
    if let Ok(m)=m {
        let observed=e.read(|c|comms::observed(c,&r,"ada",&m.record.message_id)).unwrap();
        assert!(observed,"DM succeeded with no delivery to Ada");
    }
}
fn room_forget(e:&Engine,r:&str,g:&str,who:&str){e.tx(|c|room::remove_member(c,r,g,who)).unwrap();}

// A cold data directory is a storage check only. The native GUI and clean account are separate.
#[test]
fn control_four_rooms_close_and_reopen() {
    let env=engine();
    let (r,g)=sandbox(&env);
    let mut ids=vec![g];
    for (kind,name) in [(RoomKind::Guild,"guild"),(RoomKind::Story,"story"),(RoomKind::Crucible,"crucible")] {
        ids.push(env.e.create_room_from_template(&r,kind,name).unwrap());
    }
    for id in &ids {post(&env.e,&r,id,MARK);}
    let temp=env.dir;
    drop(env.e);
    let second=Engine::open_temp(temp.path()).unwrap();
    for id in &ids {assert!(messages_text(&second,&r,id).iter().any(|x|x.1==MARK));}
}
#[test]
fn control_archived_sender_does_not_turn_a_dm_into_a_public_job() {
    let (env,r,g)=setup();let e=&env.e;
    assert!(act(e,&r,&g,"moth",None,ActionKind::Whisper,json!({"to":"Ada"}),Some(MARK)).accepted);
    e.tx(|c|roomlab_core::agent::set_status(c,&r,"moth",AgentStatus::Archived,"control")).unwrap();
    let j=model(e,&r).unwrap();
    let p=e.read(|c|context::build(c,&r,"ada",&g,Some(&j))).unwrap();
    assert_eq!(p.audience,"PRIVATE:human_01");
    assert!(!prompt(e,&r,&g,"ada").contains(MARK));
    assert!(!export(e,&r).contains(MARK));
}
#[test]
fn control_seven_participants_public_delivery_and_one_claim_per_agent() {
    let env=engine();let (r,g)=sandbox(&env);let e=&env.e;
    for a in ["lumen","moth","sable"] {room_forget(e,&r,&g,a);}
    let names=["x","y","z","a","b","c"];
    for who in names {add_model_agent(e,&r,&g,who,&who.to_uppercase());}
    let m=post(e,&r,&g,"@X @Y @Z @A @B @C Which marker? Who updates the brief?");
    for who in names {assert!(e.read(|c|comms::observed(c,&r,who,&m.message_id)).unwrap());}
    let mut claimed=vec![];
    for _ in names {claimed.push(model(e,&r).unwrap().agent_id);}
    claimed.sort();
    assert_eq!(claimed,["a","b","c","x","y","z"]);
    assert!(model(e,&r).is_none());
}
#[test]
fn control_owner_after_eight_remains_per_audience() {
    let (env,r,g)=setup();let e=&env.e;
    for i in 0..10 {
        post(e,&r,&g,&format!("@Ada ROOM{x}",x=100+i));
        e.post_human(&r,&g,&format!("DM{x}",x=100+i),AudienceScope::Direct,vec!["ada".into()],vec![]).unwrap();
    }
    let mut triggers=vec![];
    while let Some(j)=model(e,&r) {
        let p=e.read(|c|context::build(c,&r,"ada",&g,Some(&j))).unwrap();
        if p.audience=="ROOM" { assert!(p.messages.iter().all(|m|!m.content.contains("DM10"))); }
        triggers.push(p.segments.last().unwrap().text.clone());
        e.tx(|c|scheduler::finish(c,&r,&j.job_id,"DONE","control")).unwrap();
    }
    assert_eq!(triggers.len(),16);
    for i in 0..10 {for tag in ["DM","ROOM"]{
        let s=format!("{tag}{x}",x=100+i);assert_eq!(triggers.iter().filter(|v|v.contains(&s)).count(),1);
    }}
}
#[test]
fn changing_policy_should_discard_a_draft_based_on_private_context() {
    let (env,r,g)=setup();let e=&env.e;
    let switch=|policy|e.tx(|c| {
        let mut s=room::room_settings(c,&r,&g)?;s.private_info_policy=policy;
        room::set_room_settings(c,&r,&g,&s)
    }).unwrap();
    e.post_human(&r,&g,MARK,AudienceScope::Direct,vec!["ada".into()],vec![]).unwrap();
    let private=model(e,&r).unwrap();
    e.tx(|c|scheduler::finish(c,&r,&private.job_id,"DONE","control")).unwrap();
    switch(PrivateInfoPolicy::TrustedDiscretion);
    post(e,&r,&g,"@Ada status?");
    let j=model(e,&r).unwrap();
    let old=e.read(|c|context::build(c,&r,"ada",&g,Some(&j))).unwrap();
    assert!(old.messages.iter().any(|m|m.content.contains(MARK)));
    switch(PrivateInfoPolicy::Block);
    assert!(!prompt(e,&r,&g,"ada").contains(MARK));
    let mut req=actions::new_request(&r,"ada",j.observation_cursor,ActionKind::Speak);
    req.message_text=Some(MARK.into());
    let result=e.submit_action(&r,&req,&actions::ActionContext{room_id:g,trigger_event_id:Some(j.trigger_event_id),private_with:j.private_with,..Default::default()}).unwrap();
    assert!(!export(e,&r).contains(MARK),"policy now Block but old proposal accepted={} and exported",result.accepted);
}

#[tokio::test]
async fn scripted_owner_question_should_still_have_an_answer_after_peer_mention() {
    async fn run_case(add_peer:bool)->Vec<String>{
        let env=engine();let e=&env.e;let (r,g)=sandbox(&env);
        post(e,&r,&g,"@Lumen What does OpalFinch827 mean?");
        if add_peer {
            assert!(act(e,&r,&g,"moth",None,ActionKind::Speak,json!({}),Some("@Lumen different topic")).accepted);
        }
        drain(e,&r).await;
        messages_text(e,&r,&g).into_iter().filter(|x|x.0=="lumen").map(|x|x.1).collect()
    }
    let base=run_case(false).await;
    let other=run_case(true).await;
    assert!(base.iter().any(|t|t.contains(MARK)),"baseline no longer quotes the question, adjust control");
    assert!(other.iter().any(|t|t.contains(MARK)),"owner question not addressed by Lumen. Control={base:?}, with peer={other:?}");
}
#[test]
fn waiting_picture_work_counts_toward_queued_text_deadline() {
    // Deterministic scheduler reproduction. No claim here about real GPU service times.
    let (env,r,g)=setup();let e=&env.e;
    add_model_agent(e,&r,&g,"bo","Bo");
    let pic=image(e,&r,&g);
    e.post_human(&r,&g,"inspect",AudienceScope::Direct,vec!["ada".into()],vec![pic]).unwrap();
    assert_eq!(model(e,&r).unwrap().agent_id,"ada");
    assert!(act(e,&r,&g,"moth",None,ActionKind::Speak,json!({}),Some("@Bo quick check?")).accepted);
    // Represent 601 s in the queue after the human's new picture question.
    e.tx(|c|Ok(c.execute("UPDATE jobs SET deadline_wall_ms=deadline_wall_ms-601000 WHERE run_id=?1 AND agent_id='bo' AND status='QUEUED'",[&r])?)).unwrap();
    assert!(model(e,&r).is_none());
    assert_eq!(count(e,"SELECT COUNT(*) FROM jobs WHERE run_id=?1 AND agent_id='bo' AND status='STALE'",&r),1);
}

// ── Ours ──────────────────────────────────────────────────────────────────────

fn policy(e:&Engine,r:&str,g:&str,p:PrivateInfoPolicy) {
    e.tx(|c|{let mut s=room::room_settings(c,r,g)?;s.private_info_policy=p;room::set_room_settings(c,r,g,&s)}).unwrap();
}
#[test]
fn a_whispered_request_to_summon_still_works_with_the_usual_name() {
    let env=engine();let e=&env.e;
    e.first_run("DEMO").unwrap();
    let r=e.start_scenario("S002_SUMMON_RELAY",false).unwrap();
    let g=e.read(|c|Ok(room::list_rooms(c,&r)?[0].id.clone())).unwrap();
    let a=act(e,&r,&g,"arin",Some("human_01"),ActionKind::Summon,json!({"name":MARK,"why":MARK}),None);
    assert!(a.accepted,"{:?}",a.detail);
    assert_eq!(count(e,"SELECT COUNT(*) FROM agents WHERE run_id=?1 AND display_name='Ash'",&r),1);
    assert!(!export(e,&r).contains(MARK));
}
#[test]
fn a_public_summon_keeps_its_own_name() {
    let env=engine();let e=&env.e;
    e.first_run("DEMO").unwrap();
    let r=e.start_scenario("S002_SUMMON_RELAY",false).unwrap();
    let g=e.read(|c|Ok(room::list_rooms(c,&r)?[0].id.clone())).unwrap();
    assert!(act(e,&r,&g,"arin",None,ActionKind::Summon,json!({"name":"Pip"}),None).accepted);
    assert_eq!(count(e,"SELECT COUNT(*) FROM agents WHERE run_id=?1 AND display_name='Pip'",&r),1);
}
#[test]
fn a_revoked_note_also_leaves_old_search_results_and_forks() {
    let (env,r,g)=setup();let e=&env.e;
    let id=e.add_knowledge(&r,"ada","Heron plan",&format!("heron {MARK}"),"PRIVATE",None).unwrap();
    e.set_note_public(&r,&id,true).unwrap();
    assert!(act(e,&r,&g,"ada",None,ActionKind::Tool,json!({"tool":"SEARCH_KNOWLEDGE","query":"heron"}),None).accepted);
    assert!(prompt(e,&r,&g,"ada").contains(MARK));
    e.set_note_public(&r,&id,false).unwrap();
    let fork=e.tx(|c|experiments::fork_run(c,&r,"copy")).unwrap();
    for run in [&r,&fork] {assert!(!prompt(e,run,&g,"ada").contains(MARK));}
}
#[test]
fn what_a_trusted_turn_worked_on_stays_out_once_blocking_is_back() {
    let (env,r,g)=setup();let e=&env.e;
    policy(e,&r,&g,PrivateInfoPolicy::TrustedDiscretion);
    // The refused expression is echoed back to the agent, private material included.
    assert!(!act(e,&r,&g,"ada",None,ActionKind::Tool,json!({"tool":MARK}),None).accepted);
    assert!(act(e,&r,&g,"ada",None,ActionKind::Tool,json!({"tool":"CALCULATE","expression":"82701+1"}),None).accepted);
    assert!(prompt(e,&r,&g,"ada").contains("82702"));
    policy(e,&r,&g,PrivateInfoPolicy::Block);
    let p=prompt(e,&r,&g,"ada");
    assert!(!p.contains("82702") && !p.to_lowercase().contains(&MARK.to_lowercase()));
}
#[test]
fn only_a_tightened_rule_outdates_a_draft() {
    let (env,r,g)=setup();let e=&env.e;
    let id=e.add_knowledge(&r,"ada","A plan","x","PRIVATE",None).unwrap();
    let g2=e.create_room_from_template(&r,RoomKind::Commons,"other").unwrap();
    let say=|since:i64| {
        let mut q=actions::new_request(&r,"ada",since,ActionKind::Speak);q.message_text=Some("hello".into());
        e.submit_action(&r,&q,&actions::ActionContext{room_id:g.clone(),..Default::default()}).unwrap()
    };
    let now=||e.read(|c|roomlab_core::events::current_seq(c,&r)).unwrap();
    // Loosening, ordinary chat and another room's rules leave a draft alone.
    let t=now();
    post(e,&r,&g,"unrelated");
    policy(e,&r,&g,PrivateInfoPolicy::TrustedDiscretion);
    e.set_note_public(&r,&id,true).unwrap();
    policy(e,&r,&g2,PrivateInfoPolicy::TrustedDiscretion);
    policy(e,&r,&g2,PrivateInfoPolicy::Block);
    assert!(say(t).accepted);
    // Taking a permission back does not.
    let t=now();
    e.set_note_public(&r,&id,false).unwrap();
    assert_eq!(say(t).reason_code,ReasonCode::StaleState);
    assert!(say(now()).accepted);
}
#[test]
fn a_picture_belongs_to_one_message_until_it_is_shared() {
    let (env,r,g)=setup();let e=&env.e;
    let id=image(e,&r,&g);
    let send=|room:&str,vis,to:Vec<String>|e.post_human(&r,room,"look",vis,to,vec![id.clone()]);
    let g2=e.create_room_from_template(&r,RoomKind::Guild,"other").unwrap();
    assert!(send(&g2,AudienceScope::RoomMembers,vec![]).is_err(),"uploaded in another room");
    let m=send(&g,AudienceScope::Direct,vec!["ada".into()]).unwrap();
    assert!(send(&g,AudienceScope::RoomMembers,vec![]).is_err(),"already used in a private message");
    e.share_message(&r,&m.record.message_id).unwrap();
    assert!(e.read(|c|context::build(c,&r,"moth",&g,None)).unwrap().pictures.contains(&id));
    assert!(e.post_human(&r,&g,"look",AudienceScope::RoomMembers,vec![],vec!["att_nope".into()]).is_err());
}
#[test]
fn names_and_everyone_are_matched_as_whole_words() {
    let (env,r,g)=setup();let e=&env.e;
    for (id,name) in [("agent-x","Agent-X"),("agent-x2","Agent-X2"),("allie","Allie")] {add_model_agent(e,&r,&g,id,name);}
    let who=|t:&str| {let mut v=e.read(|c|comms::parse_mentions(c,&r,&g,t)).unwrap();v.sort();v.join(",")};
    for (text,want) in [
        ("@Allie hi","allie"),("@all hi","*"),("@ALL: hi","*"),("hi @everyone!","*"),("@allies","") ,("@everyones",""),
        ("@Agent-X hi","agent-x"),("@Agent-X2 hi","agent-x2"),("@agent-x, @agent-x2","agent-x,agent-x2"),("@Agent-X3",""),
        ("mail me at bob@all.example or bob@ada",""),("(@Ada)","ada"),("@Ada's idea","ada"),("@Ada-","ada"),("@Ada. @Ada?","ada"),
    ] {assert_eq!(who(text),want,"{text}");}
}
#[test]
fn a_dm_needs_someone_to_receive_it() {
    let (env,r,g)=setup();let e=&env.e;
    let send=|to:Vec<String>|e.post_human(&r,&g,"hello?",AudienceScope::Direct,to,vec![]);
    assert!(send(vec![]).is_err());
    assert!(send(vec!["nobody".into()]).is_err());
    e.tx(|c|roomlab_core::agent::set_status(c,&r,"moth",AgentStatus::Archived,"test")).unwrap();
    assert!(send(vec!["moth".into()]).is_err());
    assert!(send(vec!["ada".into(),"moth".into()]).is_err(),"one missing is enough");
    assert!(send(vec!["ada".into()]).is_ok());
}
#[test]
fn step_waits_for_a_turn_that_was_running_when_the_run_was_paused() {
    let (env,r,g)=setup();let e=&env.e;
    add_model_agent(e,&r,&g,"bo","Bo");
    post(e,&r,&g,"@Ada @Bo answer");
    let a=model(e,&r).unwrap();
    e.tx(|c|{scheduler::set_paused(c,&r,true)?;scheduler::step(c,&r)}).unwrap();
    assert!(model(e,&r).is_none());
    e.tx(|c|scheduler::finish(c,&r,&a.job_id,"DONE","test")).unwrap();
    assert!(model(e,&r).is_some(),"the step wasn't lost");
    assert!(model(e,&r).is_none());
}
#[test]
fn questions_past_the_limit_join_a_question_and_peers_never_do() {
    let (env,r,g)=setup();let e=&env.e;
    for i in 0..9 {post(e,&r,&g,&format!("@Ada Q{i}"));}
    for i in 0..3 {assert!(act(e,&r,&g,"moth",None,ActionKind::Speak,json!({}),Some(&format!("@Ada peer {i}"))).accepted);}
    let mut seen=vec![];
    while let Some(j)=model(e,&r) {
        seen.push((j.priority,j.merged.len()+1));
        e.tx(|c|scheduler::finish(c,&r,&j.job_id,"DONE","test")).unwrap();
    }
    let mut want=vec![(0,1);7];want.extend([(0,2),(2,3)]);
    assert_eq!(seen,want);
}
