//! Pictures reach the model itself, under the same privacy rule as text.
mod common;

use std::io::Cursor;
use std::sync::atomic::Ordering;

use base64::Engine as _;
use common::*;
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
use roomlab_core::contracts::*;
use roomlab_core::{attachments, context, Engine};
use serde_json::Value;

const RED: Rgba<u8> = Rgba([220, 20, 20, 255]);
const BLUE: Rgba<u8> = Rgba([20, 20, 220, 255]);

fn picture(w: u32, h: u32, colour: Rgba<u8>, f: ImageFormat) -> Vec<u8> {
    let mut out = Cursor::new(vec![]);
    let img = DynamicImage::ImageRgba8(RgbaImage::from_pixel(w, h, colour));
    // JPEG has no transparency.
    if f == ImageFormat::Jpeg { img.to_rgb8().write_to(&mut out, f) } else { img.write_to(&mut out, f) }.unwrap();
    out.into_inner()
}

fn attach(e: &Engine, run: &str, room: &str, bytes: &[u8]) -> String {
    e.tx(|c| attachments::store(c, &e.paths.attachments, run, room, "human_01", "p.png", bytes)).unwrap().id
}

fn post(e: &Engine, run: &str, room: &str, text: &str, atts: Vec<String>) {
    e.post_human(run, room, text, AudienceScope::RoomMembers, vec![], atts).unwrap();
}

fn dm(e: &Engine, run: &str, room: &str, text: &str, atts: Vec<String>) {
    e.post_human(run, room, text, AudienceScope::Direct, vec!["ada".into()], atts).unwrap();
}

/// Everything in the user turn that is text, joined.
fn text_of(chat: &Value) -> String {
    match &chat["messages"][1]["content"] {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts.iter().filter_map(|p| p["text"].as_str()).collect::<Vec<_>>().join("\n"),
        other => panic!("unexpected content {other}"),
    }
}

/// (mime, decoded picture) for each picture sent.
fn pictures(chat: &Value) -> Vec<(String, DynamicImage)> {
    let Some(parts) = chat["messages"][1]["content"].as_array() else { return vec![] };
    parts
        .iter()
        .filter_map(|p| p["image_url"]["url"].as_str())
        .map(|u| {
            let (mime, b64) = u.strip_prefix("data:").unwrap().split_once(";base64,").unwrap();
            let bytes = base64::engine::general_purpose::STANDARD.decode(b64).unwrap();
            (mime.to_string(), image::load_from_memory(&bytes).unwrap())
        })
        .collect()
}

fn is_colour(img: &DynamicImage, want: Rgba<u8>) -> bool {
    let p = img.to_rgba8();
    let got = p.get_pixel(p.width() / 2, p.height() / 2);
    got.0.iter().zip(want.0).all(|(a, b)| a.abs_diff(b) < 12)
}

/// Ada is the only agent, on a stub whose model can see.
async fn seeing(replies: &[&str]) -> (TestEnv, String, String, Stub) {
    let env = engine();
    let (run, room) = sandbox(&env);
    env.e.tx(|c| {
        for a in ["lumen", "moth", "sable"] {
            roomlab_core::room::remove_member(c, &run, &room, a)?;
        }
        Ok(())
    }).unwrap();
    add_model_agent(&env.e, &run, &room, "ada", "Ada");
    let stub = start_stub(replies.iter().map(|r| r.to_string()).collect(), 0).await;
    stub.log.vision.store(true, Ordering::SeqCst);
    point_provider_at(&env.e, &stub.base_url, "stub-model");
    (env, run, room, stub)
}

const OK: &str = r#"{"action":"SPEAK","message_text":"I see it."}"#;

#[tokio::test]
async fn a_picture_reaches_a_model_that_can_see() {
    let (env, run, room, stub) = seeing(&[OK]).await;
    let a = attach(&env.e, &run, &room, &picture(64, 48, RED, ImageFormat::Png));
    post(&env.e, &run, &room, "@Ada what is this?", vec![a]);
    drain(&env.e, &run).await;
    let chat = &stub.log.chats()[0];
    let p = pictures(chat);
    assert_eq!(p.len(), 1, "the picture itself is sent");
    assert!(is_colour(&p[0].1, RED));
    assert!(!text_of(chat).contains("cannot see images"));
    assert!(text_of(chat).contains("what is this?"));
}

#[tokio::test]
async fn a_dm_picture_never_enters_a_public_turn() {
    let (env, run, room, stub) = seeing(&[OK]).await;
    let secret = attach(&env.e, &run, &room, &picture(64, 48, RED, ImageFormat::Png));
    dm(&env.e, &run, &room, "just for you", vec![secret]);
    drain(&env.e, &run).await;
    let open = attach(&env.e, &run, &room, &picture(64, 48, BLUE, ImageFormat::Png));
    post(&env.e, &run, &room, "@Ada and this one?", vec![open]);
    drain(&env.e, &run).await;
    let chats = stub.log.chats();
    assert!(pictures(&chats[0]).iter().any(|p| is_colour(&p.1, RED)), "she sees it in the DM");
    let public = pictures(&chats[1]);
    assert_eq!(public.len(), 1);
    assert!(is_colour(&public[0].1, BLUE), "only the public picture");
}

#[tokio::test]
async fn every_format_arrives_as_png_or_jpeg() {
    for (f, mime) in [(ImageFormat::Png, "image/png"), (ImageFormat::Jpeg, "image/jpeg"), (ImageFormat::WebP, "image/png"), (ImageFormat::Gif, "image/png")] {
        let (env, run, room, stub) = seeing(&[OK]).await;
        let a = attach(&env.e, &run, &room, &picture(64, 48, RED, f));
        post(&env.e, &run, &room, "@Ada look", vec![a]);
        drain(&env.e, &run).await;
        let p = pictures(&stub.log.chats()[0]);
        assert_eq!(p.len(), 1, "{f:?}");
        assert_eq!(p[0].0, mime, "{f:?}");
        assert!(is_colour(&p[0].1, RED), "{f:?}");
    }
}

fn notices(e: &Engine, run: &str) -> i64 {
    count(e, "SELECT COUNT(*) FROM messages WHERE run_id=?1 AND author_id='gateway'", run)
}

fn last_status(e: &Engine, run: &str) -> String {
    e.read(|c| Ok(c.query_row("SELECT json_extract(payload_json,'$.pictures.status') FROM events WHERE run_id=?1 AND event_type='INFERENCE_COMPLETED' ORDER BY seq DESC LIMIT 1", [run], |r| r.get(0))?)).unwrap()
}

#[tokio::test]
async fn models_that_cannot_see_get_words_only() {
    for (vision, model, mode) in [(false, "stub-model", PictureMode::Auto), (true, "stub-model-2", PictureMode::Auto), (true, "stub-model", PictureMode::Off)] {
        let (env, run, room, stub) = seeing(&[OK]).await;
        stub.log.vision.store(vision, Ordering::SeqCst);
        env.e.update_settings(|s| { s.provider.model_id = Some(model.into()); s.provider.pictures = mode; }).unwrap();
        let a = attach(&env.e, &run, &room, &picture(64, 48, RED, ImageFormat::Png));
        post(&env.e, &run, &room, "@Ada look", vec![a]);
        drain(&env.e, &run).await;
        let chat = &stub.log.chats()[0];
        assert!(pictures(chat).is_empty(), "{model} {mode:?}");
        assert!(text_of(chat).contains("you cannot see images"), "and the agent is told so");
        assert_eq!(last_status(&env.e, &run), "MODEL_CANNOT_SEE");
    }
}

#[tokio::test]
async fn on_sends_pictures_to_a_server_that_does_not_say() {
    let (env, run, room, stub) = seeing(&[OK]).await;
    stub.log.vision.store(false, Ordering::SeqCst);
    env.e.update_settings(|s| s.provider.pictures = PictureMode::On).unwrap();
    let a = attach(&env.e, &run, &room, &picture(64, 48, RED, ImageFormat::Png));
    post(&env.e, &run, &room, "@Ada look", vec![a]);
    drain(&env.e, &run).await;
    assert_eq!(pictures(&stub.log.chats()[0]).len(), 1);
}

#[tokio::test]
async fn a_refused_picture_does_not_cost_the_reply_and_is_not_retried_forever() {
    for how in [Refusal::Http, Refusal::InStream] {
        let (env, run, room, stub) = seeing(&[OK]).await;
        *stub.log.refuse_pictures.lock().unwrap() = how;
        let a = attach(&env.e, &run, &room, &picture(1, 1, RED, ImageFormat::Png));
        post(&env.e, &run, &room, "@Ada look", vec![a]);
        drain(&env.e, &run).await;
        let chats = stub.log.chats();
        assert!(text_of(chats.last().unwrap()).contains("you cannot see images"));
        assert_eq!(count(&env.e, "SELECT COUNT(*) FROM messages WHERE run_id=?1 AND author_id='ada'", &run), 1, "she still answers");
        assert_eq!((notices(&env.e, &run), last_status(&env.e, &run).as_str()), (1, "REFUSED"));
        // The next turn doesn't send it again, and a different picture still gets its chance.
        *stub.log.refuse_pictures.lock().unwrap() = Refusal::No;
        let b = attach(&env.e, &run, &room, &picture(64, 48, BLUE, ImageFormat::Png));
        post(&env.e, &run, &room, "@Ada and this?", vec![b]);
        drain(&env.e, &run).await;
        let sent = pictures(stub.log.chats().last().unwrap());
        assert_eq!(sent.len(), 1);
        assert!(is_colour(&sent[0].1, BLUE));
        assert!(text_of(stub.log.chats().last().unwrap()).contains("not shown on this turn"));
        assert_eq!(notices(&env.e, &run), 1);
    }
}

/// With every picture on every turn, a local model took a minute to begin.
#[tokio::test]
async fn an_older_picture_comes_back_when_it_is_mentioned() {
    let (env, run, room, stub) = seeing(&[OK]).await;
    let a = attach(&env.e, &run, &room, &picture(30, 20, RED, ImageFormat::Png));
    post(&env.e, &run, &room, "@Ada my car", vec![a]);
    drain(&env.e, &run).await;
    post(&env.e, &run, &room, "@Ada and what colour is it?", vec![]);
    drain(&env.e, &run).await;
    let last = || stub.log.chats().pop().unwrap();
    assert_eq!(pictures(&last()).len(), 1, "a few messages later it is still there");
    for i in 0..context::PICTURE_LINES {
        post(&env.e, &run, &room, &format!("Something else, {i}."), vec![]);
    }
    env.e.tx(|c| roomlab_core::scheduler::cancel_queued(c, &run, "test")).unwrap();
    post(&env.e, &run, &room, "@Ada what's for lunch?", vec![]);
    drain(&env.e, &run).await;
    assert!(pictures(&last()).is_empty());
    assert!(text_of(&last()).contains("my car [a picture from earlier, not shown on this turn]"));
    post(&env.e, &run, &room, "@Ada look at the picture again: how many doors?", vec![]);
    drain(&env.e, &run).await;
    assert_eq!(pictures(&last()).len(), 1);
    assert!(text_of(&last()).contains("my car [picture 1]"));
}

/// Asked which model they are, agents made something up.
#[tokio::test]
async fn an_agent_knows_which_model_it_is() {
    let (env, run, room, stub) = seeing(&[OK]).await;
    post(&env.e, &run, &room, "@Ada which model are you?", vec![]);
    drain(&env.e, &run).await;
    assert!(stub.log.chats()[0]["messages"][0].to_string().contains("writes your replies is “stub-model”"));
}

#[tokio::test]
async fn at_most_four_pictures_and_the_numbers_match() {
    let (env, run, room, stub) = seeing(&[OK]).await;
    // Six pictures of increasing width identify themselves.
    for w in 1..=6u32 {
        let a = attach(&env.e, &run, &room, &picture(w * 10, 20, RED, ImageFormat::Png));
        post(&env.e, &run, &room, &format!("width {}", w * 10), vec![a]);
    }
    post(&env.e, &run, &room, "@Ada compare them", vec![]);
    drain(&env.e, &run).await;
    let chat = stub.log.chats().pop().unwrap();
    assert_eq!(pictures(&chat).iter().map(|p| p.1.width()).collect::<Vec<_>>(), [30, 40, 50, 60], "newest four, in chat order");
    let t = text_of(&chat);
    assert!(t.contains("width 30 [picture 1]") && t.contains("width 60 [picture 4]"));
    assert!(t.contains("width 20 [a picture you are not shown on this turn]"));
}

#[tokio::test]
async fn a_changed_or_missing_file_is_not_sent() {
    let (env, run, room, stub) = seeing(&[OK]).await;
    let a = attach(&env.e, &run, &room, &picture(64, 48, RED, ImageFormat::Png));
    std::fs::write(env.e.paths.attachments.join(format!("{a}.png")), picture(64, 48, BLUE, ImageFormat::Png)).unwrap();
    post(&env.e, &run, &room, "@Ada look", vec![a]);
    drain(&env.e, &run).await;
    let chat = &stub.log.chats()[0];
    assert!(pictures(chat).is_empty());
    assert!(text_of(chat).contains("not shown on this turn"));
    assert_eq!(last_status(&env.e, &run), "UNREADABLE");
}

#[tokio::test]
async fn sharing_a_private_picture_releases_it() {
    let (env, run, room, stub) = seeing(&[OK]).await;
    let a = attach(&env.e, &run, &room, &picture(64, 48, RED, ImageFormat::Png));
    let m = env.e.post_human(&run, &room, "private", AudienceScope::Direct, vec!["ada".into()], vec![a]).unwrap();
    drain(&env.e, &run).await;
    env.e.share_message(&run, &m.record.message_id).unwrap();
    post(&env.e, &run, &room, "@Ada tell everyone what it shows", vec![]);
    drain(&env.e, &run).await;
    assert_eq!(pictures(stub.log.chats().last().unwrap()).len(), 1);
}

#[tokio::test]
async fn auto_never_sends_pictures_to_another_computer() {
    let (env, _run, _room, stub) = seeing(&[OK]).await;
    let mut t = roomlab_core::providers::resolve("local/default", None, &env.e.settings().provider, None, None).unwrap();
    assert!(env.e.can_see(PictureMode::Auto, &t).await, "this server says its model can see");
    // The same willing server, but at an address that isn't this computer.
    t.is_loopback = false;
    let asked = stub.log.bodies().len();
    assert!(!env.e.can_see(PictureMode::Auto, &t).await);
    assert_eq!(stub.log.bodies().len(), asked, "it isn't even asked");
    assert!(env.e.can_see(PictureMode::On, &t).await);
}

#[test]
fn settings_saved_by_the_last_version_still_load() {
    let old = r#"{"first_run_complete":true,"mode":"LOCAL_CONNECTED","provider":{"provider_kind":"LOCAL_CONNECTED","base_url":"http://127.0.0.1:1234/v1","model_id":"m","remote_acknowledged":false,"timeout_secs":120,"temperature":0.7,"reasoning_allowance_tokens":900}}"#;
    let s: roomlab_core::settings::Settings = serde_json::from_str(old).unwrap();
    assert_eq!((s.provider.reasoning_allowance_tokens, s.provider.pictures), (900, PictureMode::Auto));
}

#[test]
fn story_rooms_say_pictures_are_not_supported() {
    let env = engine();
    let (run, _) = sandbox(&env);
    let story = env.e.create_room_from_template(&run, RoomKind::Story, "keep").unwrap();
    let a = attach(&env.e, &run, &story, &picture(8, 8, RED, ImageFormat::Png));
    let err = env.e.post_human(&run, &story, "look", AudienceScope::RoomMembers, vec![], vec![a]).unwrap_err();
    assert!(err.to_string().contains("Story"), "not dropped silently");
}

fn decode(url: &str) -> DynamicImage {
    image::load_from_memory(&base64::engine::general_purpose::STANDARD.decode(url.split_once(',').unwrap().1).unwrap()).unwrap()
}

#[test]
fn big_pictures_shrink_and_transparency_becomes_white() {
    let big = decode(&attachments::for_model(&picture(3000, 1500, RED, ImageFormat::Png)).unwrap());
    assert_eq!((big.width(), big.height()), (1536, 768));
    let clear = decode(&attachments::for_model(&picture(20, 20, Rgba([0, 0, 0, 0]), ImageFormat::Png)).unwrap());
    assert!(is_colour(&clear, Rgba([255, 255, 255, 255])));
    assert!(attachments::for_model(b"\x89PNG\r\n\x1a\nnot really").is_err());
}

#[test]
fn phone_photos_are_turned_upright_and_lose_their_hidden_data() {
    let jpg = picture(60, 20, RED, ImageFormat::Jpeg);
    // EXIF block: "rotate 90 degrees", followed by text standing in for a GPS location.
    let mut exif = b"Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0".to_vec();
    exif.extend_from_slice(b"SECRET-LOCATION");
    let mut photo = jpg[..2].to_vec();
    photo.extend_from_slice(&[0xFF, 0xE1]);
    photo.extend_from_slice(&((exif.len() + 2) as u16).to_be_bytes());
    photo.extend_from_slice(&exif);
    photo.extend_from_slice(&jpg[2..]);
    let url = attachments::for_model(&photo).unwrap();
    let out = decode(&url);
    assert_eq!((out.width(), out.height()), (20, 60));
    let raw = base64::engine::general_purpose::STANDARD.decode(url.split_once(',').unwrap().1).unwrap();
    assert!(!raw.windows(15).any(|w| w == b"SECRET-LOCATION"));
}
