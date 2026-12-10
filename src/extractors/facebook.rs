use super::*;
use crate::http::{HttpClient, sleep_jitter, url_encode};
use sha2::{Sha256, Digest};
use std::collections::{HashMap, HashSet};

pub fn decode_escaped_url(raw:&str)->String{
    let sanitized: String=raw.chars().filter(|c|*c!='\r'&&*c!='\n'&&*c!='\t').collect();
    let s=sanitized.trim();
    if let Ok(v)=serde_json::from_str::<serde_json::Value>(&format!("\"{}\"",s.replace('"',"\\\""))){ if let Some(st)=v.as_str(){return st.to_string();} }
    // manual escapes
    let mut out=String::new(); let chars:Vec<char>=s.chars().collect(); let mut i=0;
    while i<chars.len(){
        if chars[i]=='\\'&&i+1<chars.len(){
            if chars[i+1]=='u'&&i+5<chars.len(){ let hex:String=chars[i+2..i+6].iter().collect(); if let Ok(n)=u32::from_str_radix(&hex,16){ if let Some(ch)=char::from_u32(n){out.push(ch);} i+=6; continue; } }
            let e=chars[i+1]; out.push(match e{ '"'=>'"','\\'=>'\\','/'=>'/', 'b'=>'\x08','f'=>'\x0c','n'=>'\n','r'=>'\r','t'=>'\t', other=>other }); i+=2; continue;
        }
        out.push(chars[i]); i+=1;
    }
    out
}
pub fn derive_facebook_media_id(url:&str, typ:&str)->(String,String){
    let hash_input_base=url.split('?').next().unwrap_or(url).to_string();
    if let Ok(parsed)=url::Url::parse(url){
        if let Some(fbid)=parsed.query_pairs().find(|(k,_)|k=="fbid").map(|(_,v)|v.to_string()){
            return (format!("fb_{}_{}",typ,fbid),format!("{}_{}",typ,fbid));
        }
        let pathname=parsed.path();
        let basename=pathname.rsplit('/').next().unwrap_or("").rsplit('.').next_back().unwrap_or("");
        let basename2=pathname.rsplit('/').next().unwrap_or("").split('.').next().unwrap_or("");
        let _=basename;
        if !basename2.is_empty()&&!["image","photo","video","media"].contains(&basename2.to_lowercase().as_str()){
            let clean:String=basename2.chars().map(|c| if c.is_ascii_alphanumeric()||c=='_'||c=='-'{c}else{'_'}).collect();
            if clean.len()>=3{ return (format!("fb_{}_{}",typ,clean),format!("{}_{}",typ,clean)); }
        }
        let hash_input=if let Some(id)=parsed.query_pairs().find(|(k,_)|k=="id").map(|(_,v)|v.to_string()){ format!("{}?id={}",pathname,id) } else { pathname.to_string() };
        let mut h=Sha256::new(); h.update(hash_input.as_bytes()); let hex=format!("{:x}",h.finalize());
        return (format!("fb_{}_{}",typ,&hex[..16]),format!("{}_{}",typ,&hex[..16]));
    }
    let mut h=Sha256::new(); h.update(hash_input_base.as_bytes()); let hex=format!("{:x}",h.finalize());
    (format!("fb_{}_{}",typ,&hex[..16]),format!("{}_{}",typ,&hex[..16]))
}
pub fn extract_facebook_media_from_html(html:&str, username:&str, counters:&mut (usize,usize))->Vec<MediaItem>{
    let mut items=Vec::new(); let mut seen:HashSet<String>=HashSet::new();
    let video_res=vec![
        regex::Regex::new(r#""browser_native_hd_url":"([^"]+)""#).unwrap(),
        regex::Regex::new(r#""browser_native_sd_url":"([^"]+)""#).unwrap(),
        regex::Regex::new(r#""playable_url_quality_hd":"([^"]+)""#).unwrap(),
        regex::Regex::new(r#""playable_url":"([^"]+)""#).unwrap(),
        regex::Regex::new(r#"(?i)<video[^>]+src=["'](https?:[^"']+)["']"#).unwrap(),
    ];
    for re in &video_res{ for cap in re.captures_iter(html){ let u=decode_escaped_url(cap.get(1).unwrap().as_str()).replace("&amp;","&"); if u.starts_with("http")&&!seen.contains(&u){ seen.insert(u.clone()); let (id,suffix)=derive_facebook_media_id(&u,"video"); items.push(MediaItem{id,url:u,filename:format!("{}_{}",username,suffix),extension:"mp4".into(),typ:"video".into(),author:Some(username.into()),platform:Some("facebook".into()),..Default::default()}); counters.1+=1; } } }
    let photo_re=regex::Regex::new(r#","(?:image|viewer_image|full_size_image|display_image)":\{"uri":"([^"]+)""#).unwrap();
    for cap in photo_re.captures_iter(html){ let u=decode_escaped_url(cap.get(1).unwrap().as_str()).replace("&amp;","&"); if !seen.contains(&u){ seen.insert(u.clone()); let (id,suffix)=derive_facebook_media_id(&u,"photo"); items.push(MediaItem{id,url:u,filename:format!("{}_{}",username,suffix),extension:"jpg".into(),typ:"photo".into(),author:Some(username.into()),platform:Some("facebook".into()),..Default::default()}); counters.0+=1; } }
    let mb_re=regex::Regex::new(r#"(?i)<img[^>]+src=["'](https://[^"'\s]*scontent[^"'\s]*\.(?:jpg|png|webp)[^"'\s]*)["']"#).unwrap();
    for cap in mb_re.captures_iter(html){ let u=decode_escaped_url(cap.get(1).unwrap().as_str()).replace("&amp;","&"); if !seen.contains(&u){ seen.insert(u.clone()); let (id,suffix)=derive_facebook_media_id(&u,"photo"); items.push(MediaItem{id,url:u,filename:format!("{}_{}",username,suffix),extension:"jpg".into(),typ:"photo".into(),author:Some(username.into()),platform:Some("facebook".into()),..Default::default()}); counters.0+=1; } }
    if items.iter().filter(|i|i.typ=="photo").count()==0{
        let sc=regex::Regex::new(r#"(?i)https://[^"'\s<>]*scontent[^"'\s<>]*\.(?:jpg|png|webp)[^"'\s<>]*"#).unwrap();
        for m in sc.find_iter(html){ let u=m.as_str().replace('\\',"").replace("&amp;","&"); if !seen.contains(&u){ seen.insert(u.clone()); let (id,suffix)=derive_facebook_media_id(&u,"photo"); items.push(MediaItem{id,url:u,filename:format!("{}_{}",username,suffix),extension:"jpg".into(),typ:"photo".into(),author:Some(username.into()),platform:Some("facebook".into()),..Default::default()}); counters.0+=1; } }
    }
    items
}
pub fn extract_facebook_pagination_cursor(html:&str)->Option<String>{
    if let Ok(re)=regex::Regex::new(r#""end_cursor":"([^"]+)""#){ if let Some(c)=re.captures(html){return Some(c.get(1).unwrap().as_str().to_string());} }
    if let Ok(re)=regex::Regex::new(r#""cursor":"([^"]+)""#){ if let Some(c)=re.captures(html){return Some(c.get(1).unwrap().as_str().to_string());} }
    if let Ok(re)=regex::Regex::new(r#"(?i)[?&](?:cursor|after)=([^"'\s&<>]+)"#){ if let Some(c)=re.captures(html){ let v=c.get(1).unwrap().as_str(); return Some(url::form_urlencoded::parse(v.as_bytes()).next().map(|(_,s)|s.to_string()).unwrap_or_else(||v.to_string())); } }
    None
}
pub fn resolve_facebook_url(href:&str,current:&str)->String{
    let clean=href.replace('\\',"").replace("&amp;","&");
    url::Url::parse(current).ok().and_then(|b|b.join(&clean).ok()).map(|u|u.to_string()).unwrap_or(clean)
}
pub fn extract_facebook_next_page_url(html:&str,current:&str)->Option<String>{
    if let Ok(re)=regex::Regex::new(r#"(?is)<div[^>]*id=["'](?:m_more_item|m_more_posts)["'][^>]*>\s*<a[^>]+href=["']([^"']+)["']"#){ if let Some(c)=re.captures(html){return Some(resolve_facebook_url(c.get(1).unwrap().as_str(),current));} }
    if let Ok(re)=regex::Regex::new(r#"(?is)<a[^>]+href=["']([^"']*(?:cursor=|after=)[^"']+)["'][^>]*>[\s\S]*?(?:See [Mm]ore|More [Pp]hotos|More|Next|Older [Pp]osts)[\s\S]*?</a>"#){ if let Some(c)=re.captures(html){return Some(resolve_facebook_url(c.get(1).unwrap().as_str(),current));} }
    if let Ok(re)=regex::Regex::new(r#"(?i)<a[^>]+href=["']([^"']*(?:[?&]|&amp;)(?:cursor|after)=[^"']+)["']"#){ if let Some(c)=re.captures(html){return Some(resolve_facebook_url(c.get(1).unwrap().as_str(),current));} }
    if let Some(cursor)=extract_facebook_pagination_cursor(html){
        if let Ok(mut u)=url::Url::parse(current){ if u.query_pairs().find(|(k,_)|k=="cursor").map(|(_,v)|v.to_string())!=Some(cursor.clone()){ u.query_pairs_mut().append_pair("cursor",&cursor); return Some(u.to_string()); } }
        else if !current.contains(&cursor){ let sep=if current.contains('?'){'&'}else{'?'}; return Some(format!("{}{}cursor={}",current,sep,url_encode(&cursor))); }
    }
    None
}
pub fn rewrite_facebook_host(raw:&str,target_host:&str)->String{
    if let Ok(mut u)=url::Url::parse(raw){ let host=u.host_str().unwrap_or("").to_lowercase(); if host=="facebook.com"||host.ends_with(".facebook.com"){ let _=u.set_host(Some(target_host)); return u.to_string(); } }
    raw.to_string()
}
pub struct FacebookExtractor{}
impl FacebookExtractor{ pub fn new()->Self{FacebookExtractor{}} }
impl Extractor for FacebookExtractor{
    fn platform(&self)->SupportedPlatform{SupportedPlatform::Facebook}
    fn extract(&self,profile:&ParsedProfile,options:&ExtractOptions,on_progress:&mut dyn FnMut(&str,usize,&str))->ExtractResult{
        let username=profile.username.clone(); let sub=options.sub_dir;
        on_progress("Profile",0,&format!("Fetching Facebook profile @{}...",username));
        let is_reel=profile.clean_url.contains("/reel/")||profile.clean_url.contains("fb.watch");
        let paths:Vec<&str>=if is_reel{vec!["reel"]}else if sub==SubDir::All{vec!["photos","videos"]}else if sub==SubDir::Photos{vec!["photos"]}else{vec!["videos"]};
        let mut out:Vec<MediaItem>=Vec::new(); let mut seen:HashSet<String>=HashSet::new(); let mut counters=(1usize,1usize);
        let mut http=HttpClient::new(Some([("Referer".into(),"https://www.facebook.com/".into())].into_iter().collect()));
        let cp=options.cookie_path.as_deref();
        for target_path in &paths{
            let desktop_url=if is_reel{profile.clean_url.clone()}else{format!("https://www.facebook.com/{}/{}",url_encode(&username),target_path)};
            let mbasic_url=if is_reel{rewrite_facebook_host(&profile.clean_url,"mbasic.facebook.com")}else{format!("https://mbasic.facebook.com/{}/{}",url_encode(&username),target_path)};
            let mobile_url=if is_reel{rewrite_facebook_host(&profile.clean_url,"m.facebook.com")}else{format!("https://m.facebook.com/{}/{}",url_encode(&username),target_path)};
            let mut current_url=desktop_url.clone();
            let mut html=http.fetch_text(&desktop_url,cp,Some("facebook.com"),0,4000,None).unwrap_or_default();
            let mut initial=extract_facebook_media_from_html(&html,&username,&mut counters);
            if initial.is_empty(){
                on_progress("Profile",out.len(),&format!("Desktop yielded 0 items. Falling back to mbasic.facebook.com for @{}/{}...",username,target_path));
                let mut hdrs=HashMap::new(); hdrs.insert("Referer".into(),"https://mbasic.facebook.com/".into());
                if let Ok(mb)=http.fetch_text(&mbasic_url,cp,Some("facebook.com"),1,5000,Some(&hdrs)){
                    let items=extract_facebook_media_from_html(&mb,&username,&mut counters);
                    if !items.is_empty()||mb.len()>200{ html=mb; current_url=mbasic_url.clone(); initial=items; }
                }
                if initial.is_empty(){
                    let mut hdrs2=HashMap::new(); hdrs2.insert("User-Agent".into(),"Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Mobile Safari/537.36".into()); hdrs2.insert("Referer".into(),"https://m.facebook.com/".into());
                    if let Ok(mh)=http.fetch_text(&mobile_url,cp,Some("facebook.com"),0,5000,Some(&hdrs2)){
                        let items=extract_facebook_media_from_html(&mh,&username,&mut counters);
                        if !items.is_empty(){ html=mh; current_url=mobile_url.clone(); initial=items; }
                    }
                }
            }
            let max_pages=options.limit.map(|l|std::cmp::max(10,(l as usize)/5+5)).unwrap_or(500);
            let mut page=1usize;
            loop{
                let items=extract_facebook_media_from_html(&html,&username,&mut counters);
                let mut page_new=0;
                for item in items{
                    if sub==SubDir::Photos&&item.typ!="photo"{continue;}
                    if sub==SubDir::Videos&&item.typ!="video"{continue;}
                    if seen.contains(&item.url){continue;}
                    seen.insert(item.url.clone()); page_new+=1;
                    let stage=if sub==SubDir::All{if *target_path=="photos"{"Photos"}else{"Videos"}}else{sub.name()};
                    let found=out.len()+1; on_progress(stage,found,&item.filename); out.push(item);
                    if let Some(l)=options.limit{ if out.len() as u64>=l{return Ok((out,HashMap::new()));} }
                }
                if page>=max_pages{break;}
                let next=match extract_facebook_next_page_url(&html,&current_url){Some(n)=>n,None=>break};
                if next==current_url{break;}
                if page_new==0&&page>1{break;}
                if std::env::var("OPEN_NAMI_TEST").is_err(){ sleep_jitter(1000,2000); }
                let mut hdrs=HashMap::new(); hdrs.insert("Referer".into(),if next.contains("mbasic"){"https://mbasic.facebook.com/".into()}else{"https://www.facebook.com/".into()});
                match http.fetch_text(&next,cp,Some("facebook.com"),1,5000,Some(&hdrs)){ Ok(h)=>{html=h;current_url=next;page+=1;} Err(_)=>break }
            }
        }
        Ok((out,HashMap::new()))
    }
}
#[cfg(test)] mod tests{ use super::*;
 #[test] fn host(){ assert_eq!(rewrite_facebook_host("https://www.facebook.com/reel/123","mbasic.facebook.com"),"https://mbasic.facebook.com/reel/123"); assert_eq!(rewrite_facebook_host("https://fb.watch/x","mbasic.facebook.com"),"https://fb.watch/x"); }
 #[test] fn extract(){ let html=r#"{"browser_native_hd_url":"https://video.fbcdn.net/v.mp4?oh=1","image":{"uri":"https:\/\/scontent.xx.fbcdn.net\/p.jpg"}}"#; let mut c=(1,1); let items=extract_facebook_media_from_html(html,"u",&mut c); assert!(items.iter().any(|i|i.typ=="video")); assert!(items.iter().any(|i|i.typ=="photo")); }
}