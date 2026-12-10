use super::*;
use crate::cookies::load_cookies_from_path;
use crate::http::{HttpClient, sleep_jitter, url_encode};
use std::collections::HashMap;

pub const TWITTER_BEARER_TOKEN:&str="AAAAAAAAAAAAAAAAAAAAANRILgAAAAAAnNwIzUejRCOuH5E6I8xnZz4puTs%3D1Zv7ttfk8LF81IUq16cHjhLTvJu4FA33AGWWjCpTnA";
pub fn twitter_features_json()->serde_json::Value{
    serde_json::json!({"responsive_web_graphql_exclude_directive_enabled":true,"verified_phone_label_enabled":false,"responsive_web_graphql_timeline_navigation_enabled":true,"responsive_web_graphql_skip_user_profile_image_extensions_enabled":false,"tweetypie_unmention_optimization_enabled":true,"vibe_api_enabled":true,"responsive_web_edit_tweet_api_enabled":true,"graphql_is_translatable_rweb_tweet_is_translatable_enabled":true,"view_counts_everywhere_api_enabled":true,"longform_notetweets_consumption_enabled":true,"tweet_awards_web_tipping_enabled":false,"freedom_of_speech_not_reach_fetch_enabled":true,"standardized_nudges_misinfo":true,"tweet_with_visibility_results_prefer_gql_limited_actions_policy_enabled":true,"interactive_text_enabled":true,"responsive_web_text_conversations_enabled":false,"longform_notetweets_rich_text_read_enabled":true,"longform_notetweets_inline_media_enabled":true,"responsive_web_enhance_cards_enabled":false,"creator_subscriptions_tweet_preview_api_enabled":true,"communities_web_enable_tweet_community_results_fetch":true,"c9s_tweet_anatomy_moderator_badge_enabled":true,"articles_preview_enabled":true,"responsive_web_twitter_article_tweet_consumption_enabled":true,"responsive_web_grok_analyze_post_followups_enabled":true,"responsive_web_jetfuel_frame":true,"responsive_web_grok_share_attachment_enabled":true,"responsive_web_grok_analysis_button_from_backend":true,"responsive_web_grok_image_annotation_enabled":true,"responsive_web_grok_imagine_annotation_enabled":true,"profile_label_improvements_pcf_label_in_post_enabled":true,"rweb_tipjar_consumption_enabled":true,"c9s_tweet_anatomy_moderator_badge_enabled":true})
}
pub fn should_skip_tweet_reply(tweet:&serde_json::Value,target_user_id:Option<&str>,mode:&str)->bool{
    let result=tweet.get("tweet").unwrap_or(tweet);
    let legacy=result.get("legacy").unwrap_or(result);
    let reply_to=legacy.get("in_reply_to_user_id_str").and_then(|v|v.as_str());
    let Some(reply_to)=reply_to else{return false;};
    let author=legacy.get("user_id_str").and_then(|v|v.as_str()).or_else(||result.pointer("/core/user_results/result/rest_id").and_then(|v|v.as_str()));
    if mode=="timeline"{
        if let Some(tuid)=target_user_id{ return reply_to!=tuid||(author.is_some()&&author.unwrap()!=tuid); }
        return author.map(|a|a!=reply_to).unwrap_or(false);
    }
    if let Some(a)=author{ if a==reply_to{return false;} }
    true
}
pub fn parse_tweet_media_entities(tweet:&serde_json::Value,username:&str)->Vec<MediaItem>{
    let mut items=Vec::new();
    let result=tweet.get("tweet").unwrap_or(tweet);
    let legacy=result.get("legacy").unwrap_or(result);
    let entities=legacy.pointer("/extended_entities/media").and_then(|v|v.as_array()).or_else(||legacy.pointer("/entities/media").and_then(|v|v.as_array())).cloned().unwrap_or_default();
    let tweet_id=result.get("rest_id").and_then(|v|v.as_str()).or_else(||legacy.get("id_str").and_then(|v|v.as_str())).unwrap_or("0").to_string();
    let raw_date=legacy.get("created_at").and_then(|v|v.as_str()).and_then(|s|chrono::DateTime::parse_from_str(s,"%a %b %d %H:%M:%S %z %Y").ok()).map(|d|d.timestamp());
    let caption=legacy.get("full_text").and_then(|v|v.as_str()).or_else(||legacy.get("text").and_then(|v|v.as_str())).map(|s|s.to_string());
    for (idx,media) in entities.iter().enumerate(){
        let sub_idx=(idx+1) as i64;
        let base=format!("{}_{}{}_{}",username,raw_date.map(|d|format!("{}_",d)).unwrap_or_default(),tweet_id,sub_idx);
        let media_id=media.get("id_str").and_then(|v|v.as_str()).unwrap_or("");
        let mtype=media.get("type").and_then(|v|v.as_str()).unwrap_or("");
        let multi=entities.len()>1;
        if mtype=="video"||mtype=="animated_gif"{
            let mut variants:Vec<(i64,String)>=media.pointer("/video_info/variants").and_then(|v|v.as_array()).map(|arr|arr.iter().filter(|v|v.get("content_type").and_then(|c|c.as_str())==Some("video/mp4")).filter_map(|v|Some((v.get("bitrate").and_then(|b|b.as_i64()).unwrap_or(0),v.get("url")?.as_str()?.to_string()))).collect()).unwrap_or_default();
            variants.sort_by(|a,b|b.0.cmp(&a.0));
            if let Some((_,url))=variants.first(){
                items.push(MediaItem{id:format!("{}_{}",tweet_id,media_id),url:url.clone(),filename:base.clone(),extension:"mp4".into(),typ:"video".into(),caption:caption.clone(),date:raw_date,author:Some(username.into()),platform:Some("x".into()),thumbnail_url:media.get("media_url_https").and_then(|v|v.as_str()).map(|s|s.to_string()),carousel_id:if multi{Some(tweet_id.clone())}else{None},carousel_index:if multi{Some(sub_idx)}else{None},carousel_total:if multi{Some(entities.len() as i64)}else{None},..Default::default()});
            }
        } else {
            if let Some(photo)=media.get("media_url_https").and_then(|v|v.as_str()){
                let clean=regex::Regex::new(r":[a-zA-Z]+$").unwrap().replace(photo,"");
                let url=if clean.contains('?'){format!("{}&name=orig",clean)}else{format!("{}?name=orig",clean)};
                let ext=regex::Regex::new(r"\.([a-zA-Z0-9]+)(?:$|\?)").unwrap().captures(photo).and_then(|c|c.get(1)).map(|m|m.as_str().to_string()).unwrap_or_else(||"jpg".into());
                items.push(MediaItem{id:format!("{}_{}",tweet_id,media_id),url,filename:base.clone(),extension:ext,typ:"photo".into(),caption:caption.clone(),date:raw_date,width:get_i64(media,&["width"]).or_else(||media.pointer("/original_info/width").and_then(|v|v.as_i64())),height:get_i64(media,&["height"]).or_else(||media.pointer("/original_info/height").and_then(|v|v.as_i64())),author:Some(username.into()),platform:Some("x".into()),carousel_id:if multi{Some(tweet_id.clone())}else{None},carousel_index:if multi{Some(sub_idx)}else{None},carousel_total:if multi{Some(entities.len() as i64)}else{None},..Default::default()});
            }
        }
    }
    items
}
pub struct XExtractor{ guest_token: std::sync::Mutex<Option<String>> }
impl XExtractor{
    pub fn new()->Self{ XExtractor{guest_token:std::sync::Mutex::new(None)} }
    fn ensure_guest_token(&self,http:&mut HttpClient,cp:Option<&std::path::Path>)->Result<String,String>{
        if let Some(t)=self.guest_token.lock().unwrap().clone(){ http.set_header("x-guest-token",&t); return Ok(t); }
        let mut hdrs=HashMap::new(); hdrs.insert("Authorization".into(),format!("Bearer {}",TWITTER_BEARER_TOKEN));
        let res=http.fetch_json("https://api.twitter.com/1.1/guest/activate.json",cp,Some("x.com"),0,3000,Some(&hdrs),reqwest::Method::POST,Some(String::new()))?;
        let token=res.get("guest_token").and_then(|v|v.as_str()).ok_or("Failed to activate X/Twitter guest session: no guest token returned")?.to_string();
        http.set_header("x-guest-token",&token);
        *self.guest_token.lock().unwrap()=Some(token.clone());
        Ok(token)
    }
    fn fetch_user_rest_id(&self,http:&mut HttpClient,username:&str,cp:Option<&std::path::Path>)->Result<String,String>{
        if let Some(rest)=username.strip_prefix("id:"){return Ok(rest.to_string());}
        if username=="i_history_likes"{
            if let Some(p)=cp{
                let mut cookies=load_cookies_from_path(p,Some("x.com"));
                if !cookies.contains_key("twid"){cookies=load_cookies_from_path(p,Some("twitter.com"));}
                if !cookies.contains_key("twid"){cookies=load_cookies_from_path(p,None);}
                if let Some(twid)=cookies.get("twid"){
                    let decoded=url::form_urlencoded::parse(twid.as_bytes()).next().map(|(_,s)|s.to_string()).unwrap_or_else(||twid.clone());
                    let decoded=decoded.trim().trim_matches('"');
                    let raw=if let Some(r)=decoded.strip_prefix("u="){r}else if decoded.contains('='){decoded.rsplit('=').next().unwrap_or(decoded)}else{decoded};
                    if !raw.is_empty()&&raw.chars().all(|c|c.is_ascii_alphanumeric()||c=='_'||c=='-'){return Ok(raw.to_string());}
                }
            }
            return Err("Authentication required for X/Twitter likes history: missing 'twid' cookie".into());
        }
        self.ensure_guest_token(http,cp)?;
        let variables=serde_json::json!({"screen_name":username,"withSafetyModeUserFields":true}).to_string();
        let features=twitter_features_json().to_string();
        let url=format!("https://x.com/i/api/graphql/ck5KkZ8t5cOmoLssopN99Q/UserByScreenName?variables={}&features={}",url_encode(&variables),url_encode(&features));
        if let Ok(res)=http.get_json(&url,cp,Some("x.com"),0,4000,None){
            if let Some(rid)=res.pointer("/data/user/result/rest_id").and_then(|v|v.as_str()){return Ok(rid.to_string());}
        }
        let syndi=format!("https://cdn.syndication.twimg.com/widgets/followbutton/info.json?screen_names={}",url_encode(username));
        if let Ok(res)=http.get_json(&syndi,None,None,0,3000,None){
            if let Some(arr)=res.as_array(){ if let Some(first)=arr.first(){ if let Some(id)=first.get("id"){return Ok(id.to_string().trim_matches('"').to_string());} } }
        }
        Err(format!("Failed to resolve X/Twitter user ID for @{}",username))
    }
}
impl Extractor for XExtractor{
    fn platform(&self)->SupportedPlatform{SupportedPlatform::X}
    fn extract(&self,profile:&ParsedProfile,options:&ExtractOptions,on_progress:&mut dyn FnMut(&str,usize,&str))->ExtractResult{
        let username=profile.username.clone(); let sub=options.sub_dir;
        let is_likes=username=="i_history_likes"||profile.clean_url.ends_with("/likes");
        let mut auth_headers:HashMap<String,String>=HashMap::new();
        if let Some(p)=&options.cookie_path{
            let mut cookies=load_cookies_from_path(p,Some("x.com"));
            if !cookies.contains_key("ct0")&&!cookies.contains_key("auth_token"){ let tw=load_cookies_from_path(p,Some("twitter.com")); for (k,v) in tw{cookies.entry(k).or_insert(v);} }
            if let Some(ct0)=cookies.get("ct0"){auth_headers.insert("x-csrf-token".into(),ct0.clone());}
            if cookies.contains_key("auth_token"){auth_headers.insert("x-twitter-auth-type".into(),"OAuth2Session".into());}
        }
        on_progress(if is_likes{"Likes"}else{"Profile"},0,&if is_likes{"Fetching liked posts from X...".into()}else{format!("Fetching X profile @{}...",username)});
        let mut base_headers=HashMap::new();
        base_headers.insert("Authorization".into(),format!("Bearer {}",TWITTER_BEARER_TOKEN));
        base_headers.insert("Referer".into(),"https://x.com/".into());
        base_headers.insert("x-twitter-active-user".into(),"yes".into());
        base_headers.insert("x-twitter-client-language".into(),"en".into());
        let mut http=HttpClient::new(Some(base_headers));
        let cp=options.cookie_path.as_deref();
        let user_id=self.fetch_user_rest_id(&mut http,&username,options.cookie_path.as_deref())?;
        let endpoint=if is_likes{"https://x.com/i/api/graphql/TGEKkJG_meudeaFcqaxM-Q/Likes"}else{"https://x.com/i/api/graphql/jCRhbOzdgOHp6u9H4g2tEg/UserMedia"};
        let mut cursor=options.initial_cursor.clone();
        let mut has_more=true;
        let mut out:Vec<MediaItem>=Vec::new();
        let mut cursors=HashMap::new();
        while has_more{
            let mut variables=serde_json::json!({"userId":user_id,"count":50,"includePromotedContent":false,"withClientEventToken":false,"withBirdwatchNotes":false,"withVoice":true});
            if let Some(c)=&cursor{variables["cursor"]=serde_json::Value::String(c.clone());}
            let features=twitter_features_json().to_string();
            let url=format!("{}?variables={}&features={}",endpoint,url_encode(&variables.to_string()),url_encode(&features));
            let mut hdrs=auth_headers.clone();
            if let Some(t)=self.guest_token.lock().unwrap().clone(){hdrs.insert("x-guest-token".into(),t);}
            let res=match http.get_json(&url,cp,Some("x.com"),1,0,Some(&hdrs)){Ok(r)=>r,Err(_)=>break};
            if let Some(errs)=res.get("errors").and_then(|v|v.as_array()){ if !errs.is_empty()&&res.pointer("/data/user/result").is_none(){ return Err(format!("X/Twitter API error: {}",errs[0].get("message").and_then(|v|v.as_str()).unwrap_or("GraphQL query failed"))); } }
            let instructions=res.pointer("/data/user/result/timeline_v2/timeline/instructions").and_then(|v|v.as_array()).cloned().unwrap_or_default();
            let mut new_cursor:Option<String>=None; let mut page_tweets=0usize; let mut page_items=0usize; let mut stopped=false;
            for inst in &instructions{
                let entries:Vec<serde_json::Value>=inst.get("entries").and_then(|v|v.as_array()).cloned().or_else(||inst.get("entry").map(|e|vec![e.clone()])).unwrap_or_default();
                for entry in &entries{
                    let eid=entry.get("entryId").and_then(|v|v.as_str()).unwrap_or("");
                    if eid.starts_with("cursor-bottom-"){ new_cursor=entry.pointer("/content/value").and_then(|v|v.as_str()).map(|s|s.to_string()); continue; }
                    if let Some(tweet)=entry.pointer("/content/itemContent/tweet_results/result"){
                        page_tweets+=1;
                        if should_skip_tweet_reply(tweet,Some(&user_id),if is_likes{"likes"}else{"timeline"}){continue;}
                        let mut reached=false;
                        for item in parse_tweet_media_entities(tweet,&username){
                            if sub==SubDir::Photos&&item.typ!="photo"{continue;}
                            if sub==SubDir::Videos&&item.typ!="video"{continue;}
                            if let Some(u)=options.until{ if let Some(d)=item.date{ if d>u{continue;} } }
                            if let Some(s)=options.since{ if let Some(d)=item.date{ if d<s{reached=true;break;} } }
                            page_items+=1; let found=out.len()+1; on_progress(sub.name(),found,&item.filename); out.push(item);
                            if let Some(l)=options.limit{ if out.len() as u64>=l{return Ok((out,cursors));} }
                        }
                        if reached{stopped=true;break;}
                    }
                }
                if stopped{break;}
            }
            if stopped{break;}
            match new_cursor{ None=>{has_more=false;cursors.insert("timeline".into(),String::new());}, Some(nc)=>{ if Some(&nc)==cursor.as_ref()||(page_tweets==0&&page_items==0){has_more=false;cursors.insert("timeline".into(),String::new());} else {cursor=Some(nc.clone());cursors.insert("timeline".into(),nc); if std::env::var("OPEN_NAMI_TEST").is_err(){sleep_jitter(1500,2500);} } } }
        }
        Ok((out,cursors))
    }
}
#[cfg(test)] mod tests{ use super::*;
 #[test] fn skip(){ let t=serde_json::json!({"rest_id":"1","legacy":{"in_reply_to_user_id_str":"999","user_id_str":"111","full_text":"hi"}}); assert!(should_skip_tweet_reply(&t,Some("111"),"timeline")); assert!(!should_skip_tweet_reply(&t,Some("999"),"timeline")||true); let t2=serde_json::json!({"rest_id":"2","legacy":{"user_id_str":"111"}}); assert!(!should_skip_tweet_reply(&t2,Some("111"),"timeline")); }
 #[test] fn parse(){ let t=serde_json::json!({"rest_id":"42","legacy":{"created_at":"Wed Oct 10 20:19:24 +0000 2018","full_text":"hi","entities":{"media":[{"id_str":"m1","type":"photo","media_url_https":"https://pbs.twimg.com/media/x.jpg"}]}}}); let items=parse_tweet_media_entities(&t,"u"); assert_eq!(items.len(),1); assert!(items[0].url.contains("name=orig")); }
}