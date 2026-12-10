use super::*;
use crate::http::{HttpClient, sleep_jitter, url_encode};
use base64::{Engine as _, engine::general_purpose::STANDARD as B64};
use sha2::{Sha256, Digest};
use std::collections::{HashMap, HashSet};

pub fn solve_tiktok_waf_challenge(html:&str)->Option<Vec<(String,String)>>{
    let extract=|id:&str|->Option<String>{
        let re=regex::Regex::new(&format!(r#"id=["']{}["']\s+class=["']([^"']+)["']"#,id)).ok()?;
        re.captures(html).and_then(|c|c.get(1)).map(|m|m.as_str().to_string())
    };
    let extract_any=|id:&str|->Option<String>{ // class before id variant
        let re=regex::Regex::new(&format!(r#"class=["']([^"']+)["'][^>]*id=["']{}["']"#,id)).ok()?;
        re.captures(html).and_then(|c|c.get(1)).map(|m|m.as_str().to_string())
    };
    let cs=extract("cs").or_else(||extract_any("cs"))?;
    let wci=extract("wci").or_else(||extract_any("wci")).unwrap_or_else(||"_wafchallengeid".into());
    let rci=extract("rci").or_else(||extract_any("rci")).unwrap_or_default();
    let rs=extract("rs").or_else(||extract_any("rs")).unwrap_or_default();
    let pad=|s:&str|{ let p=(4-(s.len()%4))%4; format!("{}{}",s,"=".repeat(p)) };
    let decoded=B64.decode(pad(&cs)).ok()?;
    let mut c: serde_json::Value=serde_json::from_slice(&decoded).ok()?;
    let cv=c.get("v")?.clone();
    let a=cv.get("a")?.as_str()?; let cc=cv.get("c")?.as_str()?;
    let base_buf=B64.decode(pad(a)).ok()?; let expected=B64.decode(pad(cc)).ok()?;
    let mut found:Option<u64>=None;
    for idx in 0..1_000_000u64{
        let mut h=Sha256::new(); h.update(&base_buf); h.update(idx.to_string().as_bytes());
        if h.finalize().as_slice()==expected.as_slice(){ found=Some(idx); break; }
    }
    let idx=found?;
    if let Some(obj)=c.as_object_mut(){ obj.insert("d".into(), serde_json::Value::String(B64.encode(idx.to_string().as_bytes()))); }
    let v=B64.encode(serde_json::to_string(&c).ok()?.as_bytes());
    let mut cookies=vec![(wci,v)];
    if !rs.is_empty()&&!rci.is_empty(){cookies.push((rci,rs));}
    Some(cookies)
}
pub fn parse_tiktok_rehydration_json(html:&str)->Option<serde_json::Value>{
    // universal
    if let Some(cap)=regex::Regex::new(r#"<script id="__UNIVERSAL_DATA_FOR_REHYDRATION__"[^>]*>([\s\S]*?)</script>"#).unwrap().captures(html){
        if let Ok(raw)=serde_json::from_str::<serde_json::Value>(cap.get(1).unwrap().as_str()){
            let scope=raw.get("__DEFAULT_SCOPE__").cloned().unwrap_or(raw); return Some(scope);
        }
    }
    if let Some(cap)=regex::Regex::new(r#"<script id="SIGI_STATE"[^>]*>([\s\S]*?)</script>"#).unwrap().captures(html){
        if let Ok(raw)=serde_json::from_str::<serde_json::Value>(cap.get(1).unwrap().as_str()){ return Some(sigi_to_scope(&raw)); }
    }
    if let Some(cap)=regex::Regex::new(r#"<script id="__NEXT_DATA__"[^>]*>([\s\S]*?)</script>"#).unwrap().captures(html){
        if let Ok(raw)=serde_json::from_str::<serde_json::Value>(cap.get(1).unwrap().as_str()){
            if let Some(pp)=raw.pointer("/props/pageProps"){ return Some(serde_json::json!({"webapp.user-detail":{"userInfo":pp.get("userInfo").cloned().unwrap_or(serde_json::Value::Null),"itemList":pp.get("items").or_else(||pp.get("itemList")).cloned().unwrap_or(serde_json::json!([]))}})); }
        }
    }
    if let Some(cap)=regex::Regex::new(r#"(?:secUid|sec_uid)["':=\s]+(MS4wLjABAAAA[\w-]{32,64})"#).unwrap().captures(html){
        return Some(serde_json::json!({"webapp.user-detail":{"userInfo":{"user":{"secUid":cap.get(1).unwrap().as_str()}},"itemList":[]}}));
    }
    None
}
fn sigi_to_scope(raw:&serde_json::Value)->serde_json::Value{
    let user=raw.pointer("/UserModule/users").and_then(|u|u.as_object()).and_then(|o|o.values().next()).cloned().unwrap_or(serde_json::Value::Null);
    let items:Vec<serde_json::Value>=raw.get("ItemModule").and_then(|u|u.as_object()).map(|o|o.values().cloned().collect()).unwrap_or_default();
    serde_json::json!({"webapp.user-detail":{"userInfo":{"user":user},"itemList":items},"SIGI_STATE":raw})
}
pub fn parse_tiktok_item(item:&serde_json::Value, username:&str)->Vec<MediaItem>{
    let mut items=Vec::new();
    let id=get_str(item,&["id","itemId"]).unwrap_or_else(||"0".into());
    let date=get_i64(item,&["createTime"]).filter(|d|*d>0);
    let caption=item.get("desc").and_then(|v|v.as_str()).map(|s|s.to_string());
    if let Some(images)=item.pointer("/imagePost/images").and_then(|v|v.as_array()){
        if !images.is_empty(){
            for (idx,img) in images.iter().enumerate(){
                let url=img.pointer("/imageURL/urlList/0").and_then(|v|v.as_str()).or_else(||img.pointer("/displayImage/urlList/0").and_then(|v|v.as_str()));
                if let Some(u)=url{ items.push(MediaItem{id:format!("{}_{}",id,idx+1),url:u.to_string(),filename:format!("{}_{}{}_{}",username,date.map(|d|format!("{}_",d)).unwrap_or_default(),id,idx+1),extension:"jpg".into(),typ:"photo".into(),caption:caption.clone(),date,author:Some(username.into()),platform:Some("tiktok".into()),carousel_id:Some(id.clone()),carousel_index:Some((idx+1) as i64),carousel_total:Some(images.len() as i64),..Default::default()}); }
            }
            return items;
        }
    }
    if let Some(video)=item.get("video"){
        let url=video.get("playAddr").and_then(|v|v.as_str()).or_else(||video.get("downloadAddr").and_then(|v|v.as_str()));
        if let Some(u)=url{ items.push(MediaItem{id:id.clone(),url:u.to_string(),filename:format!("{}_{}{}",username,date.map(|d|format!("{}_",d)).unwrap_or_default(),id),extension:"mp4".into(),typ:"video".into(),caption,width:get_i64(video,&["width"]),height:get_i64(video,&["height"]),thumbnail_url:video.get("cover").and_then(|v|v.as_str()).or_else(||video.get("originCover").and_then(|v|v.as_str())).map(|s|s.to_string()),author:Some(username.into()),platform:Some("tiktok".into()),date,..Default::default()}); }
    }
    items
}
pub struct TikTokExtractor{ }
impl TikTokExtractor{ pub fn new()->Self{TikTokExtractor{}} }
impl Extractor for TikTokExtractor{
    fn platform(&self)->SupportedPlatform{SupportedPlatform::Tiktok}
    fn extract(&self, profile:&ParsedProfile, options:&ExtractOptions, on_progress:&mut dyn FnMut(&str,usize,&str)) -> ExtractResult{
        let username=profile.username.trim_start_matches('@').to_string();
        let sub=options.sub_dir;
        on_progress(sub.name(),0,&format!("Fetching TikTok profile @{}...",username));
        let profile_url=format!("https://www.tiktok.com/@{}",username);
        let mut http=HttpClient::new(Some([("Referer".into(),"https://www.tiktok.com/".into())].into_iter().collect()));
        let cp=options.cookie_path.as_deref();
        let mut html=http.fetch_text(&profile_url,cp,Some("tiktok.com"),0,4000,None)?;
        if let Some(cookies)=solve_tiktok_waf_challenge(&html){
            for (n,v) in &cookies{http.set_cookie(n,v);}
            if let Ok(h2)=http.fetch_text(&profile_url,cp,Some("tiktok.com"),0,4000,None){ html=h2; }
        }
        let scope=parse_tiktok_rehydration_json(&html);
        let user_detail=scope.as_ref().and_then(|s|s.get("webapp.user-detail"));
        let sec_uid=user_detail.and_then(|u|u.pointer("/userInfo/user/secUid")).and_then(|v|v.as_str()).map(|s|s.to_string());
        let mut out:Vec<MediaItem>=Vec::new();
        let mut emitted:HashSet<String>=HashSet::new();
        let mut cursors:HashMap<String,String>=HashMap::new();
        let mut push_items=|raw_items:&[serde_json::Value], out:&mut Vec<MediaItem>, emitted:&mut HashSet<String>, stop_since:&mut bool|{
            for raw in raw_items{
                for item in parse_tiktok_item(raw,&username){
                    if sub==SubDir::Photos&&item.typ!="photo"{continue;}
                    if sub==SubDir::Videos&&item.typ!="video"{continue;}
                    if emitted.contains(&item.id){continue;}
                    if let Some(u)=options.until{ if let Some(d)=item.date{ if d>u{continue;} } }
                    if let Some(s)=options.since{ if let Some(d)=item.date{ if d<s{*stop_since=true; break;} } }
                    emitted.insert(item.id.clone());
                    let found=out.len()+1; on_progress(sub.name(),found,&item.filename);
                    out.push(item);
                    if let Some(l)=options.limit{ if out.len() as u64>=l{return;} }
                }
                if *stop_since{break;}
            }
        };
        let initial:Vec<serde_json::Value>=user_detail.and_then(|u|u.get("itemList")).and_then(|v|v.as_array()).cloned().unwrap_or_default();
        let mut stopped=false; push_items(&initial,&mut out,&mut emitted,&mut stopped);
        if stopped||options.limit.map(|l|out.len() as u64>=l).unwrap_or(false){ return Ok((out,cursors)); }
        let Some(sec_uid)=sec_uid else{ return Ok((out,cursors)); };
        let mut cursor=options.initial_cursor.clone().unwrap_or_else(||"0".to_string());
        let mut has_more=true; let mut visited:HashSet<String>=HashSet::new();
        while has_more{
            if visited.contains(&cursor){break;} visited.insert(cursor.clone());
            if let Some(l)=options.limit{ if out.len() as u64>=l{break;} }
            let device_id=format!("{}", 7250000000000000000u64 + (rand::random::<u64>()%75000000000000000));
            let cursor_ms=if cursor=="0"{ format!("{}", chrono::Utc::now().timestamp_millis()*1000) } else { cursor.clone() };
            let params=[("aid","1988"),("app_language","en"),("app_name","tiktok_web"),("browser_language","en-US"),("browser_name","Mozilla"),("browser_online","true"),("browser_platform","Win32"),("browser_version","5.0 (Windows)"),("channel","tiktok_web"),("cookie_enabled","true"),("device_id",&device_id),("device_platform","web_pc"),("focus_state","true"),("from_page","user"),("history_len","2"),("is_fullscreen","false"),("is_page_visible","true"),("language","en"),("os","windows"),("region","US"),("screen_height","1080"),("screen_width","1920"),("tz_name","UTC"),("secUid",&sec_uid),("type","1"),("count","15"),("cursor",&cursor_ms)];
            let qs=params.iter().map(|(k,v)|format!("{}={}",url_encode(k),url_encode(v))).collect::<Vec<_>>().join("&");
            let creator_url=format!("https://www.tiktok.com/api/creator/item_list/?{}",qs);
            let mut headers=HashMap::new(); headers.insert("Referer".into(),profile_url.clone());
            let res=http.get_json(&creator_url,cp,Some("tiktok.com"),1,0,Some(&headers)).ok();
            let mut items:Vec<serde_json::Value>=res.as_ref().and_then(|r|r.get("itemList")).and_then(|v|v.as_array()).cloned().unwrap_or_default();
            let mut next_cursor=String::new();
            if !items.is_empty(){
                if let Some(last)=items.last(){ if let Some(ct)=get_i64(last,&["createTime"]){ next_cursor=format!("{}",ct*1000); } }
                has_more=res.as_ref().map(|r|r.get("hasMorePrevious").or_else(||r.get("hasMore")).and_then(|v|v.as_bool()).unwrap_or(false)).unwrap_or(false) && !next_cursor.is_empty() && next_cursor!=cursor;
            } else {
                let params2=[("aid","1988"),("app_name","tiktok_web"),("device_platform","web_pc"),("channel","tiktok_web"),("device_id",&device_id),("secUid",&sec_uid),("count","30"),("cursor",&cursor),("post_item_list_request_type","0")];
                let qs2=params2.iter().map(|(k,v)|format!("{}={}",url_encode(k),url_encode(v))).collect::<Vec<_>>().join("&");
                let post_url=format!("https://www.tiktok.com/api/post/item_list/?{}",qs2);
                match http.get_json(&post_url,cp,Some("tiktok.com"),1,0,Some(&headers)){
                    Ok(r)=>{ items=r.get("itemList").and_then(|v|v.as_array()).cloned().unwrap_or_default(); has_more=r.get("hasMore").and_then(|v|v.as_bool()).unwrap_or(false); next_cursor=r.get("cursor").map(|v|v.to_string().trim_matches('"').to_string()).unwrap_or_else(||"0".into()); }
                    Err(e)=>{ debug_log("tiktok","post/item_list",&e); break; }
                }
            }
            if items.is_empty(){break;}
            let mut reached=false; push_items(&items,&mut out,&mut emitted,&mut reached);
            if reached{break;}
            cursor=if next_cursor.is_empty(){"0".into()}else{next_cursor};
            if has_more&&cursor!="0"{cursors.insert("timeline".into(),cursor.clone());}else{cursors.insert("timeline".into(),String::new());}
            if std::env::var("OPEN_NAMI_TEST").is_err(){ sleep_jitter(1000,2000); }
        }
        Ok((out,cursors))
    }
}
#[cfg(test)] mod tests{ use super::*;
 #[test] fn waf_roundtrip(){
   // build challenge: a = base64("hello"), find idx such that sha256(base+idx)=expected; construct with idx 42
   let base=b"hello"; let mut h=Sha256::new(); h.update(base); h.update(b"42"); let expected=h.finalize();
   let c=serde_json::json!({"v":{"a":B64.encode(base),"c":B64.encode(&expected)}});
   let cs=B64.encode(serde_json::to_string(&c).unwrap().as_bytes());
   let html=format!(r#"<div id="cs" class="{}"></div><div id="wci" class="_wafchallengeid"></div>"#,cs);
   let sol=solve_tiktok_waf_challenge(&html).unwrap(); assert_eq!(sol[0].0,"_wafchallengeid");
   let decoded=B64.decode(&sol[0].1).unwrap(); let v:serde_json::Value=serde_json::from_slice(&decoded).unwrap(); assert_eq!(v.get("d").unwrap().as_str().unwrap(), B64.encode(b"42"));
 }
 #[test] fn parse_item(){ let it=serde_json::json!({"id":"123","createTime":1700000000,"desc":"hi","video":{"playAddr":"https://v/x.mp4","width":720,"height":1280}}); let items=parse_tiktok_item(&it,"u"); assert_eq!(items.len(),1); assert_eq!(items[0].typ,"video"); }
}