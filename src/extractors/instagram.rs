use super::*;
use crate::cookies::load_cookies_from_path;
use crate::http::{HttpClient, sleep_jitter, url_encode};
use std::collections::{HashMap, HashSet};

pub const IG_APP_ID:&str="936619743392459";
pub const IG_TIMELINE_QUERY_HASH:&str="69cba40317214236af40e7efa697781d";
pub const IG_POLARIS_DOC_ID:&str="39229011733413759";

fn is_auth_error(msg:&str)->bool{ ["401","403","login_required","checkpoint_required","not-logged-in"].iter().any(|t|msg.contains(t)) }
fn auth_error(kind:&str)->String{ format!("Instagram {} require an active authenticated session. Your session cookie is missing or expired. Update your cookies in Settings (^s).",kind) }

pub fn parse_ig_node_to_media_items(node:&serde_json::Value, username:&str)->Vec<MediaItem>{
    let mut items=Vec::new();
    let base_id=get_str(node,&["shortcode","id","pk"]).unwrap_or_default();
    let date=get_i64(node,&["taken_at_timestamp","taken_at"]);
    let caption=node.pointer("/edge_media_to_caption/edges/0/node/text").and_then(|v|v.as_str()).or_else(||node.pointer("/caption/text").and_then(|v|v.as_str())).or_else(||node.get("caption").and_then(|v|v.as_str())).map(|s|s.to_string());
    let children:Vec<serde_json::Value>=node.pointer("/edge_sidecar_to_children/edges").and_then(|v|v.as_array()).map(|arr|arr.iter().filter_map(|e|e.get("node").cloned()).collect()).or_else(||node.get("carousel_media").and_then(|v|v.as_array()).cloned()).unwrap_or_default();
    if !children.is_empty(){
        for (idx,child) in children.iter().enumerate(){
            let sub=parse_ig_node_to_media_items(child,username);
            for mut item in sub{
                item.id=format!("{}_{}",base_id,idx+1);
                item.filename=format!("{}_{}{}_{}",username,date.map(|d|format!("{}_",d)).unwrap_or_default(),base_id,idx+1);
                item.author=Some(username.into()); item.platform=Some("instagram".into());
                if item.caption.is_none(){item.caption=caption.clone();}
                item.carousel_id=Some(base_id.clone()); item.carousel_index=Some((idx+1) as i64); item.carousel_total=Some(children.len() as i64);
                items.push(item);
            }
        }
        return items;
    }
    let is_video=node.get("is_video").and_then(|v|v.as_bool()).unwrap_or(false)||node.get("video_url").is_some()||node.get("video_versions").and_then(|v|v.as_array()).map(|a|!a.is_empty()).unwrap_or(false);
    let prefix=format!("{}_{}{}",username,date.map(|d|format!("{}_",d)).unwrap_or_default(),base_id);
    if is_video{
        let video=node.get("video_versions").and_then(|v|v.as_array()).and_then(|a|a.first());
        let video_url=node.get("video_url").and_then(|v|v.as_str()).or_else(||video.and_then(|v|v.get("url")).and_then(|v|v.as_str()));
        if let Some(u)=video_url{
            items.push(MediaItem{id:base_id.clone(),url:u.to_string(),filename:prefix,extension:"mp4".into(),typ:"video".into(),caption,date,width:video.and_then(|v|get_i64(v,&["width"])).or_else(||node.pointer("/dimensions/width").and_then(|v|v.as_i64())),height:video.and_then(|v|get_i64(v,&["height"])).or_else(||node.pointer("/dimensions/height").and_then(|v|v.as_i64())),thumbnail_url:node.get("display_url").and_then(|v|v.as_str()).map(|s|s.to_string()),author:Some(username.into()),platform:Some("instagram".into()),..Default::default()});
            return items;
        }
        // fallthrough to photo
    }
    let candidate=node.pointer("/image_versions2/candidates/0");
    let photo_url=candidate.and_then(|c|c.get("url")).and_then(|v|v.as_str()).or_else(||node.get("display_url").and_then(|v|v.as_str()));
    if let Some(u)=photo_url{
        items.push(MediaItem{id:base_id,url:u.to_string(),filename:prefix,extension:"jpg".into(),typ:"photo".into(),caption,date,width:candidate.and_then(|c|get_i64(c,&["width"])).or_else(||node.pointer("/dimensions/width").and_then(|v|v.as_i64())),height:candidate.and_then(|c|get_i64(c,&["height"])).or_else(||node.pointer("/dimensions/height").and_then(|v|v.as_i64())),author:Some(username.into()),platform:Some("instagram".into()),..Default::default()});
    }
    items
}
pub fn parse_reel_item_to_media_item(item:&serde_json::Value,username:&str)->Option<MediaItem>{
    let id=get_str(item,&["id","pk"]).unwrap_or_else(||"0".into());
    let date=get_i64(item,&["taken_at","created_at"]);
    let caption=item.pointer("/caption/text").and_then(|v|v.as_str()).or_else(||item.get("caption").and_then(|v|v.as_str())).map(|s|s.to_string());
    let is_video=item.get("media_type").and_then(|v|v.as_i64())==Some(2)||item.get("video_versions").and_then(|v|v.as_array()).map(|a|!a.is_empty()).unwrap_or(false);
    let prefix=format!("{}_{}{}",username,date.map(|d|format!("{}_",d)).unwrap_or_default(),id);
    if is_video{
        let video=item.get("video_versions").and_then(|v|v.as_array())?.first()?;
        let url=video.get("url")?.as_str()?;
        Some(MediaItem{id,url:url.into(),filename:prefix,extension:"mp4".into(),typ:"video".into(),caption,date,width:get_i64(video,&["width"]).or_else(||get_i64(item,&["original_width"])),height:get_i64(video,&["height"]).or_else(||get_i64(item,&["original_height"])),thumbnail_url:item.pointer("/image_versions2/candidates/0/url").and_then(|v|v.as_str()).map(|s|s.to_string()),author:Some(username.into()),platform:Some("instagram".into()),..Default::default()})
    } else {
        let cand=item.pointer("/image_versions2/candidates/0")?;
        let url=cand.get("url")?.as_str()?;
        Some(MediaItem{id,url:url.into(),filename:prefix,extension:"jpg".into(),typ:"photo".into(),caption,date,width:get_i64(cand,&["width"]).or_else(||get_i64(item,&["original_width"])),height:get_i64(cand,&["height"]).or_else(||get_i64(item,&["original_height"])),author:Some(username.into()),platform:Some("instagram".into()),..Default::default()})
    }
}
#[derive(Default,Clone)] pub struct WebTokens{ pub lsd:Option<String>, pub fb_dtsg:Option<String>, pub csrf_token:Option<String>, pub user_id:Option<String> }

pub struct InstagramExtractor{}
impl InstagramExtractor{
    pub fn new()->Self{InstagramExtractor{}}
    fn base_http(&self)->HttpClient{ let mut h=HashMap::new(); h.insert("X-IG-App-ID".into(),IG_APP_ID.into()); h.insert("Referer".into(),"https://www.instagram.com/".into()); HttpClient::new(Some(h)) }
    fn fetch_user_profile(&self,http:&mut HttpClient,username:&str,cp:Option<&std::path::Path>)->Result<serde_json::Value,String>{
        let url=format!("https://www.instagram.com/api/v1/users/web_profile_info/?username={}",url_encode(username));
        let mut hdrs=HashMap::new(); hdrs.insert("X-IG-App-ID".into(),IG_APP_ID.into()); hdrs.insert("Referer".into(),format!("https://www.instagram.com/{}/",username));
        let res=http.get_json(&url,cp,Some("instagram.com"),0,4000,Some(&hdrs))?;
        let user=res.pointer("/data/user").cloned().ok_or_else(||format!("Instagram user not found or private profile: {}",username))?;
        if user.get("is_private").and_then(|v|v.as_bool())==Some(true){
            let following=user.pointer("/friendship_status/following").and_then(|v|v.as_bool()).unwrap_or_else(||user.get("followed_by_viewer").and_then(|v|v.as_bool()).unwrap_or(false));
            if !following{ return Err(format!("Instagram profile @{} is private. You must provide a session cookie jar of an account following this profile.",username)); }
        }
        Ok(user)
    }
    fn fetch_web_tokens(&self,http:&mut HttpClient,username:&str,cp:Option<&std::path::Path>)->WebTokens{
        let mut tokens=WebTokens::default();
        if let Some(p)=cp{ let cookies=load_cookies_from_path(p,Some("instagram.com")); if let Some(c)=cookies.get("csrftoken"){tokens.csrf_token=Some(c.clone());} }
        if tokens.csrf_token.is_none(){ tokens.csrf_token=Some(format!("{:032x}",rand::random::<u128>())); }
        let url=format!("https://www.instagram.com/{}/",url_encode(username));
        let mut hdrs=HashMap::new(); hdrs.insert("Accept".into(),"text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8".into());
        if let Ok(html)=http.fetch_text(&url,cp,Some("instagram.com"),0,0,Some(&hdrs)){
            if let Ok(re)=regex::Regex::new(r#"id="__eqmc"[^>]*>([^<]+)</script>"#){ if let Some(c)=re.captures(&html){ if let Ok(eq)=serde_json::from_str::<serde_json::Value>(c.get(1).unwrap().as_str()){ tokens.lsd=eq.get("l").and_then(|v|v.as_str()).map(|s|s.to_string()); tokens.fb_dtsg=eq.get("f").and_then(|v|v.as_str()).map(|s|s.to_string()); } } }
            if tokens.lsd.is_none(){ if let Ok(re)=regex::Regex::new(r#""lsd":"([^"]+)""#){ if let Some(c)=re.captures(&html){tokens.lsd=Some(c.get(1).unwrap().as_str().into());} } }
            if tokens.fb_dtsg.is_none(){ if let Ok(re)=regex::Regex::new(r#""dtsg":\{"token":"([^"]+)""#){ if let Some(c)=re.captures(&html){tokens.fb_dtsg=Some(c.get(1).unwrap().as_str().into());} } }
            if let Ok(re)=regex::Regex::new(r#"["](?:profile_id|user_id)["]":"([^"]+)""#){ if let Some(c)=re.captures(&html){tokens.user_id=Some(c.get(1).unwrap().as_str().into());} }
        }
        tokens
    }
    fn graphql_post(&self,http:&mut HttpClient,doc_id:&str,friendly:&str,variables:&serde_json::Value,tokens:&WebTokens,username:&str,cp:Option<&std::path::Path>)->Result<serde_json::Value,String>{
        let mut form=url::form_urlencoded::Serializer::new(String::new());
        for (k,v) in [("av","17841415137994167"),("__d","www"),("__user","0"),("__a","1"),("__req","0"),("__hs","20731.HYP:instagram_web_pkg.2.1...0"),("dpr","1"),("__ccg","EXCELLENT"),("__rev","1049285836"),("__hsi","7693193318680449885"),("__comet_req","7"),("jazoest","26461"),("fb_api_caller_class","RelayModern"),("fb_api_req_friendly_name",friendly),("server_timestamps","true")] { form.append_pair(k,v); }
        form.append_pair("variables",&variables.to_string()); form.append_pair("doc_id",doc_id);
        if let Some(t)=&tokens.fb_dtsg{form.append_pair("fb_dtsg",t);}
        if let Some(t)=&tokens.lsd{form.append_pair("lsd",t);}
        let body=form.finish();
        let mut hdrs=HashMap::new();
        for (k,v) in [("Accept","*/*"),("Content-Type","application/x-www-form-urlencoded"),("X-IG-App-ID",IG_APP_ID),("X-IG-Max-Touch-Points","0"),("X-FB-Friendly-Name",friendly),("Referer",&format!("https://www.instagram.com/{}/",username)),("Origin","https://www.instagram.com"),("X-ASBD-ID","359341"),("Sec-Fetch-Dest","empty"),("Sec-Fetch-Mode","cors"),("Sec-Fetch-Site","same-origin")] { hdrs.insert(k.to_string(),v.to_string()); }
        if let Some(t)=&tokens.csrf_token{hdrs.insert("X-CSRFToken".into(),t.clone());}
        if let Some(t)=&tokens.lsd{hdrs.insert("X-FB-LSD".into(),t.clone());}
        http.fetch_json("https://www.instagram.com/api/graphql",cp,Some("instagram.com"),1,0,Some(&hdrs),reqwest::Method::POST,Some(body))
    }
    fn fetch_posts_tab(&self,http:&mut HttpClient,username:&str,cursor:Option<&str>,tokens:&WebTokens,cp:Option<&std::path::Path>)->Result<(Vec<serde_json::Value>,bool,Option<String>,Option<String>),String>{
        let variables=serde_json::json!({"after":cursor,"before":null,"data":{"count":12,"include_reel_media_seen_timestamp":true,"include_relationship_info":true,"latest_besties_reel_media":true,"latest_reel_media":true},"first":12,"include_multi_captions":true,"last":null,"username":username,"__relay_internal__pv__PolarisMultiCaptionCarouselEnabledrelayprovider":true});
        let res=self.graphql_post(http,IG_POLARIS_DOC_ID,"PolarisProfilePostsTabContentQuery_connection",&variables,tokens,username,cp)?;
        let conn=res.pointer("/data/xdt_api__v1__feed__user_timeline_graphql_connection").or_else(||res.pointer("/data/user/edge_owner_to_timeline_media"));
        if let Some(conn)=conn{
            let edges=conn.get("edges").and_then(|v|v.as_array()).cloned().unwrap_or_default();
            if !edges.is_empty(){
                let mut uid=None;
                for e in &edges{ if let Some(n)=e.get("node"){ if let Some(o)=n.get("owner_id"){ uid=if let Some(s)=o.as_str(){Some(s.to_string())}else{o.get("pk").or_else(||o.get("id")).map(|v|v.to_string().trim_matches('"').to_string())}; } if uid.is_none(){ uid=n.pointer("/user/pk").map(|v|v.to_string().trim_matches('"').to_string()).or_else(||n.pointer("/user/id").and_then(|v|v.as_str()).map(|s|s.to_string())); } if uid.is_none(){ if let Some(idstr)=n.get("id").and_then(|v|v.as_str()){ if idstr.contains('_'){uid=Some(idstr.rsplit('_').next().unwrap().to_string());} } } if uid.is_some(){break;} } }
                let has=conn.pointer("/page_info/has_next_page").and_then(|v|v.as_bool()).unwrap_or(false);
                let next=conn.pointer("/page_info/end_cursor").and_then(|v|v.as_str()).map(|s|s.to_string());
                return Ok((edges,has,next,uid));
            }
        }
        if let Some(errs)=res.get("errors").and_then(|v|v.as_array()){ if !errs.is_empty(){ let msg=errs.iter().map(|e|e.get("message").and_then(|v|v.as_str()).unwrap_or("").to_string()).collect::<Vec<_>>().join("; "); return Err(format!("Instagram GraphQL query error: {}",msg)); } }
        Ok((vec![],false,None,None))
    }
    fn fetch_next_posts_page(&self,http:&mut HttpClient,user_id:&str,username:&str,cursor:&str,tokens:&WebTokens,cp:Option<&std::path::Path>)->Result<(Vec<serde_json::Value>,bool,Option<String>),String>{
        match self.fetch_posts_tab(http,username,Some(cursor),tokens,cp){ Ok((e,h,n,_)) if !e.is_empty()=>return Ok((e,h,n)), Ok(_)=>{}, Err(e)=>debug_log("instagram","PolarisProfilePostsTabContentQuery_connection",&e) }
        if !user_id.is_empty(){
            let variables=serde_json::json!({"id":user_id,"first":12,"after":cursor});
            let url=format!("https://www.instagram.com/graphql/query/?query_hash={}&variables={}",IG_TIMELINE_QUERY_HASH,url_encode(&variables.to_string()));
            let mut hdrs=HashMap::new(); hdrs.insert("Referer".into(),format!("https://www.instagram.com/{}/",username));
            if let Ok(res)=http.get_json(&url,cp,Some("instagram.com"),1,0,Some(&hdrs)){
                if let Some(conn)=res.pointer("/data/user/edge_owner_to_timeline_media"){ let edges=conn.get("edges").and_then(|v|v.as_array()).cloned().unwrap_or_default(); if !edges.is_empty(){ return Ok((edges,conn.pointer("/page_info/has_next_page").and_then(|v|v.as_bool()).unwrap_or(false),conn.pointer("/page_info/end_cursor").and_then(|v|v.as_str()).map(|s|s.to_string()))); } }
            }
            // REST fallback
            let rest_url=format!("https://www.instagram.com/api/v1/feed/user/{}/?count=12&max_id={}",url_encode(user_id),url_encode(cursor));
            if let Ok(res)=http.get_json(&rest_url,cp,Some("instagram.com"),1,0,Some(&hdrs)){
                if let Some(items)=res.get("items").and_then(|v|v.as_array()){
                    let edges:Vec<serde_json::Value>=items.iter().map(|it|serde_json::json!({"node":it})).collect();
                    let has=res.get("more_available").and_then(|v|v.as_bool()).unwrap_or(!edges.is_empty());
                    let next=res.get("max_id").and_then(|v|v.as_str()).map(|s|s.to_string());
                    return Ok((edges,has,next));
                }
            }
        }
        Ok((vec![],false,None))
    }
    fn fetch_reels_media(&self,http:&mut HttpClient,reel_ids:&[String],tokens:&WebTokens,cp:Option<&std::path::Path>)->Result<Vec<serde_json::Value>,String>{
        if reel_ids.is_empty(){return Ok(vec![]);}
        // GraphQL attempt
        let variables=serde_json::json!({"initial_reel_id":reel_ids[0],"reel_ids":reel_ids,"first":3,"last":2,"__relay_internal__pv__PolarisCommunityNoteStoriesLabelEnabledrelayprovider":true});
        if let Ok(res)=self.graphql_post(http,"28262315486766731","PolarisStoriesV3ReelPageGalleryQuery",&variables,tokens,"",cp){
            if let Some(edges)=res.pointer("/data/xdt_api__v1__feed__reels_media__connection/edges").and_then(|v|v.as_array()){
                let nodes:Vec<serde_json::Value>=edges.iter().filter_map(|e|e.get("node").cloned()).collect();
                if !nodes.is_empty(){return Ok(nodes);}
            }
        }
        let ids=reel_ids.join(",");
        let url=format!("https://www.instagram.com/api/v1/feed/reels_media/?reel_ids={}",url_encode(&ids));
        let mut hdrs=HashMap::new(); hdrs.insert("X-IG-App-ID".into(),IG_APP_ID.into()); hdrs.insert("Referer".into(),"https://www.instagram.com/".into());
        let res=http.get_json(&url,cp,Some("instagram.com"),1,0,Some(&hdrs))?;
        if let Some(msg)=res.get("message").and_then(|v|v.as_str()){ if msg=="login_required"||msg=="checkpoint_required"{ return Err(auth_error("Stories")); } }
        if let Some(r)=res.get("reels_media").and_then(|v|v.as_array()){return Ok(r.clone());}
        if let Some(r)=res.get("reels").and_then(|v|v.as_object()){return Ok(r.values().cloned().collect());}
        Ok(vec![])
    }
    fn fetch_highlights_tray(&self,http:&mut HttpClient,user_id:&str,tokens:&WebTokens,cp:Option<&std::path::Path>)->Result<Vec<serde_json::Value>,String>{
        let variables=serde_json::json!({"user_id":user_id});
        if let Ok(res)=self.graphql_post(http,"38168009559465141","ProfileStoryHighlightsTrayContentQuery_connection",&variables,tokens,"",cp){
            if let Some(edges)=res.pointer("/data/highlights/edges").and_then(|v|v.as_array()){ return Ok(edges.iter().filter_map(|e|e.get("node").cloned()).collect()); }
            if let Some(errs)=res.get("errors").and_then(|v|v.as_array()){ let msg=errs.iter().map(|e|e.get("message").and_then(|v|v.as_str()).unwrap_or("")).collect::<Vec<_>>().join("; "); if is_auth_error(&msg){return Err(auth_error("Highlights"));} }
        }
        let url=format!("https://www.instagram.com/api/v1/highlights/{}/highlights_tray/",url_encode(user_id));
        let mut hdrs=HashMap::new(); hdrs.insert("X-IG-App-ID".into(),IG_APP_ID.into()); hdrs.insert("Referer".into(),"https://www.instagram.com/".into());
        match http.get_json(&url,cp,Some("instagram.com"),1,0,Some(&hdrs)){
            Ok(res)=>{ if let Some(msg)=res.get("message").and_then(|v|v.as_str()){ if msg=="login_required"||msg=="checkpoint_required"{return Err(auth_error("Highlights"));} } Ok(res.get("tray").and_then(|v|v.as_array()).cloned().unwrap_or_default()) }
            Err(e)=>{ if is_auth_error(&e){Err(auth_error("Highlights"))}else{debug_log("instagram","Highlights legacy REST",&e); Ok(vec![])} }
        }
    }
}
impl Extractor for InstagramExtractor{
    fn platform(&self)->SupportedPlatform{SupportedPlatform::Instagram}
    fn extract(&self,profile:&ParsedProfile,options:&ExtractOptions,on_progress:&mut dyn FnMut(&str,usize,&str))->ExtractResult{
        let username=profile.username.trim_start_matches('@').to_string();
        let sub=options.sub_dir; let cp=options.cookie_path.as_deref();
        let mut http=self.base_http();
        let user=http2_profile(self,&mut http,&username,cp);
        let tokens=self.fetch_web_tokens(&mut http,&username,cp);
        let mut user_id=user.as_ref().and_then(|u|get_str(u,&["id","pk"])).or_else(||tokens.user_id.clone());
        if (user_id.is_none()||user_id.as_deref()==Some("[object Object]"))&&(sub==SubDir::Stories||sub==SubDir::Highlights){
            if let Ok((_,_,_,uid))=self.fetch_posts_tab(&mut http,&username,None,&tokens,cp){ if uid.is_some()&&uid.as_deref()!=Some("[object Object]"){user_id=uid;} }
        }
        if sub==SubDir::Stories||sub==SubDir::Highlights{
            let uid=user_id.clone().filter(|s|!s.is_empty()&&s!="[object Object]").ok_or_else(||format!("Could not resolve user ID for @{}.",username))?;
            if sub==SubDir::Stories{
                on_progress("Stories",0,&format!("Fetching stories for @{}...",username));
                let reels=self.fetch_reels_media(&mut http,&[uid],&tokens,cp)?;
                let mut out=Vec::new();
                for reel in &reels{ if let Some(items)=reel.get("items").and_then(|v|v.as_array()){ for raw in items{ if let Some(item)=parse_reel_item_to_media_item(raw,&username){ let f=out.len()+1; on_progress("Stories",f,&item.filename); out.push(item); if let Some(l)=options.limit{if out.len() as u64>=l{break;}} } } }}
                return Ok((out,HashMap::new()));
            } else {
                on_progress("Highlights",0,&format!("Fetching highlights tray for @{}...",username));
                let tray=self.fetch_highlights_tray(&mut http,&uid,&tokens,cp)?;
                let ids:Vec<String>=tray.iter().filter_map(|t|get_str(t,&["id"])).collect();
                if ids.is_empty(){ return Ok((vec![],HashMap::new())); }
                let mut out=Vec::new();
                for chunk in ids.chunks(5){
                    let reels=self.fetch_reels_media(&mut http,chunk,&tokens,cp).unwrap_or_default();
                    for reel in &reels{ if let Some(items)=reel.get("items").and_then(|v|v.as_array()){ for raw in items{ if let Some(item)=parse_reel_item_to_media_item(raw,&username){ let f=out.len()+1; on_progress("Highlights",f,&item.filename); out.push(item); } } } }
                    if std::env::var("OPEN_NAMI_TEST").is_err(){sleep_jitter(1000,1500);}
                }
                return Ok((out,HashMap::new()));
            }
        }
        // Photos / Videos / All timeline
        let mut out:Vec<MediaItem>=Vec::new(); let mut emitted:HashSet<String>=HashSet::new(); let mut cursors=HashMap::new();
        let (mut edges,mut has_next,mut end_cursor)=match &user{
            Some(u)=>(u.pointer("/edge_owner_to_timeline_media/edges").and_then(|v|v.as_array()).cloned().unwrap_or_default(), u.pointer("/edge_owner_to_timeline_media/page_info/has_next_page").and_then(|v|v.as_bool()).unwrap_or(false), u.pointer("/edge_owner_to_timeline_media/page_info/end_cursor").and_then(|v|v.as_str()).map(|s|s.to_string())),
            None=>(vec![],false,None)
        };
        if let Some(init)=&options.initial_cursor{
            end_cursor=Some(init.clone()); has_next=true; edges=vec![];
            if let Ok((e,h,n))=self.fetch_next_posts_page(&mut http,user_id.as_deref().unwrap_or(""),&username,init,&tokens,cp){edges=e;has_next=h;end_cursor=n;}
        } else if user.is_none(){
            if let Ok((e,h,n,uid))=self.fetch_posts_tab(&mut http,&username,None,&tokens,cp){edges=e;has_next=h;end_cursor=n; if user_id.is_none(){user_id=uid;}}
        }
        // Videos under All also include reels (felix) if present in web_profile
        if sub==SubDir::Videos||sub==SubDir::All{
            if let Some(u)=&user{
                if let Some(felix)=u.get("edge_felix_video_timeline").and_then(|v|v.get("edges")).and_then(|v|v.as_array()){
                    for e in felix{ if let Some(node)=e.get("node"){ for item in parse_ig_node_to_media_items(node,&username){ if item.typ!="video"{continue;} if emitted.contains(&item.id){continue;} emitted.insert(item.id.clone()); let f=out.len()+1; on_progress(sub.name(),f,&item.filename); out.push(item); } } }
                }
            }
        }
        loop{
            let mut reached=false;
            for edge in &edges{
                let Some(node)=edge.get("node") else{continue;};
                for item in parse_ig_node_to_media_items(node,&username){
                    if sub==SubDir::Photos&&item.typ!="photo"{continue;}
                    if sub==SubDir::Videos&&item.typ!="video"{continue;}
                    if let Some(u)=options.until{ if let Some(d)=item.date{ if d>u{continue;} } }
                    if let Some(s)=options.since{ if let Some(d)=item.date{ if d<s{reached=true;break;} } }
                    if emitted.contains(&item.id){continue;} emitted.insert(item.id.clone());
                    let f=out.len()+1; on_progress(sub.name(),f,&item.filename); out.push(item);
                    if let Some(l)=options.limit{ if out.len() as u64>=l{return Ok((out,cursors));} }
                }
                if reached{break;}
            }
            if reached{break;}
            if !has_next||end_cursor.is_none(){cursors.insert("timeline".into(),String::new());break;}
            let cur=end_cursor.clone().unwrap(); cursors.insert("timeline".into(),cur.clone());
            if std::env::var("OPEN_NAMI_TEST").is_err(){sleep_jitter(1500,2500);}
            match self.fetch_next_posts_page(&mut http,user_id.as_deref().unwrap_or(""),&username,&cur,&tokens,cp){ Ok((e,h,n))=>{edges=e;has_next=h;end_cursor=n; if edges.is_empty(){break;}}, Err(_)=>break }
        }
        Ok((out,cursors))
    }
}
fn http2_profile(ex:&InstagramExtractor,http:&mut HttpClient,username:&str,cp:Option<&std::path::Path>)->Option<serde_json::Value>{
    match ex.fetch_user_profile(http,username,cp){Ok(u)=>Some(u),Err(e)=>{debug_log("instagram","fetchUserProfile",&e);None}}
}
#[cfg(test)] mod tests{ use super::*;
 #[test] fn node(){ let n=serde_json::json!({"id":"1","shortcode":"ABC","is_video":false,"display_url":"https://x/y.jpg","taken_at_timestamp":1700000000}); let items=parse_ig_node_to_media_items(&n,"natgeo"); assert_eq!(items[0].filename,"natgeo_1700000000_ABC"); }
 #[test] fn carousel(){ let n=serde_json::json!({"id":"1","shortcode":"C1","edge_sidecar_to_children":{"edges":[{"node":{"id":"a","display_url":"https://x/1.jpg"}},{"node":{"id":"b","display_url":"https://x/2.jpg"}}]}}); let items=parse_ig_node_to_media_items(&n,"u"); assert_eq!(items.len(),2); assert_eq!(items[1].carousel_index,Some(2)); }
}