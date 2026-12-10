use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub fn compare_semver(v1:&str,v2:&str)->i32{
    let clean=|s:&str| s.trim().trim_start_matches('v').split('.').map(|n|n.parse::<i64>().unwrap_or(0)).collect::<Vec<_>>();
    let a=clean(v1); let b=clean(v2); let len=std::cmp::max(a.len(),b.len());
    for i in 0..len{ let x=*a.get(i).unwrap_or(&0); let y=*b.get(i).unwrap_or(&0); if x<y{return -1;} if x>y{return 1;} } 0
}
pub fn default_update_cache_path()->PathBuf{ if let Ok(v)=std::env::var("OPEN_NAMI_UPDATE_CACHE"){ if !v.trim().is_empty(){return crate::paths::absolutize(&std::path::PathBuf::from(v.trim()));} } dirs::home_dir().unwrap_or_default().join(".open-nami").join("update-check.json") }
pub fn default_announcement_cache_path()->PathBuf{ if let Ok(v)=std::env::var("OPEN_NAMI_ANNOUNCEMENT_CACHE"){ if !v.trim().is_empty(){return crate::paths::absolutize(&std::path::PathBuf::from(v.trim()));} } dirs::home_dir().unwrap_or_default().join(".open-nami").join("announcements.json") }
#[derive(Debug,Clone,Serialize,Deserialize)] pub struct UpdateInfo{ #[serde(rename="latestVersion",skip_serializing_if="Option::is_none")] pub latest_version:Option<String>, #[serde(rename="lastChecked")] pub last_checked:i64, pub update_available:bool }
pub fn get_cached_update_info(current:&str)->Option<UpdateInfo>{
    let path=default_update_cache_path(); let raw=std::fs::read_to_string(path).ok()?;
    let v:serde_json::Value=serde_json::from_str(&raw).ok()?;
    let latest=v.get("latestVersion")?.as_str()?.to_string();
    Some(UpdateInfo{update_available:compare_semver(current,&latest)<0,last_checked:v.get("lastChecked").and_then(|x|x.as_i64()).unwrap_or(0),latest_version:Some(latest)})
}
pub fn check_for_update(current:&str)->UpdateInfo{
    if std::env::var("NO_UPDATE_NOTIFIER").map(|v|v=="1").unwrap_or(false)||std::env::var("OPEN_NAMI_NO_UPDATE").map(|v|v=="1").unwrap_or(false){
        // still return cached if any? TS returns no update
        return UpdateInfo{latest_version:None,last_checked:now_ms(),update_available:false};
    }
    if let Some(c)=get_cached_update_info(current){ if now_ms()-c.last_checked<24*60*60*1000{return c;} }
    let client=reqwest::blocking::Client::builder().timeout(std::time::Duration::from_millis(3000)).build();
    if let Ok(client)=client{
        if let Ok(resp)=client.get("https://api.github.com/repos/OpenSelena/open-nami/releases/latest").header("Accept","application/vnd.github+json").header("User-Agent",format!("open-nami/{}",current)).send(){
            if resp.status().is_success(){
                if let Ok(data)=resp.json::<serde_json::Value>(){
                    if let Some(ver)=data.get("tag_name").and_then(|v|v.as_str()).map(|s|s.trim().trim_start_matches('v')){
                        let info=UpdateInfo{latest_version:Some(ver.to_string()),last_checked:now_ms(),update_available:compare_semver(current,ver)<0};
                        let path=default_update_cache_path(); if let Some(p)=path.parent(){let _=std::fs::create_dir_all(p);} let _=std::fs::write(&path,serde_json::to_string_pretty(&serde_json::json!({"lastChecked":info.last_checked,"latestVersion":ver})).unwrap_or_default());
                        return info;
                    }
                }
            }
        }
    }
    UpdateInfo{latest_version:None,last_checked:now_ms(),update_available:false}
}
fn now_ms()->i64{ std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d|d.as_millis() as i64).unwrap_or(0) }

#[derive(Debug,Clone,Serialize,Deserialize)] pub struct Announcement{ pub id:String, pub title:String, pub message:String, #[serde(skip_serializing_if="Option::is_none")] pub url:Option<String>, #[serde(skip_serializing_if="Option::is_none")] pub level:Option<String>, #[serde(rename="expiresAt",skip_serializing_if="Option::is_none")] pub expires_at:Option<String>, #[serde(rename="minVersion",skip_serializing_if="Option::is_none")] pub min_version:Option<String>, #[serde(rename="maxVersion",skip_serializing_if="Option::is_none")] pub max_version:Option<String> }
#[derive(Debug,Clone,Serialize,Deserialize)] pub struct AnnouncementCache{ #[serde(rename="lastChecked")] pub last_checked:i64, #[serde(rename="activeAnnouncement")] pub active_announcement:Option<Announcement>, #[serde(rename="dismissedIds")] pub dismissed_ids:Vec<String> }
pub fn is_announcement_eligible(a:&serde_json::Value,current:&str,dismissed:&[String])->bool{
    let Some(id)=a.get("id").and_then(|v|v.as_str()) else{return false;}; if id.trim().is_empty(){return false;}
    let Some(title)=a.get("title").and_then(|v|v.as_str()) else{return false;}; if title.trim().is_empty(){return false;}
    let Some(msg)=a.get("message").and_then(|v|v.as_str()) else{return false;}; if msg.trim().is_empty(){return false;}
    if dismissed.iter().any(|d|d==id.trim()){return false;}
    if let Some(exp)=a.get("expiresAt").and_then(|v|v.as_str()){ if let Ok(dt)=chrono::DateTime::parse_from_rfc3339(exp.trim()){ if chrono::Utc::now()>dt{return false;} } }
    if let Some(min)=a.get("minVersion").and_then(|v|v.as_str()){ if compare_semver(current,min.trim())<0{return false;} }
    if let Some(max)=a.get("maxVersion").and_then(|v|v.as_str()){ if compare_semver(current,max.trim())>0{return false;} }
    true
}
pub fn parse_announcements_payload(payload:&serde_json::Value,current:&str,dismissed:&[String])->Option<Announcement>{
    let items:Vec<serde_json::Value>=if let Some(arr)=payload.as_array(){arr.clone()}else{vec![payload.clone()]};
    for it in items{ if is_announcement_eligible(&it,current,dismissed){ return serde_json::from_value(it).ok(); } } None
}
fn load_announcement_cache()->AnnouncementCache{
    let path=default_announcement_cache_path();
    if let Ok(raw)=std::fs::read_to_string(&path){ if let Ok(v)=serde_json::from_str::<serde_json::Value>(&raw){ return AnnouncementCache{last_checked:v.get("lastChecked").and_then(|x|x.as_i64()).unwrap_or(0),active_announcement:v.get("activeAnnouncement").and_then(|x|serde_json::from_value(x.clone()).ok()),dismissed_ids:v.get("dismissedIds").and_then(|x|x.as_array()).map(|a|a.iter().filter_map(|s|s.as_str().map(|s|s.to_string())).collect()).unwrap_or_default()}; } }
    AnnouncementCache{last_checked:0,active_announcement:None,dismissed_ids:vec![]}
}
fn save_announcement_cache(cache:&AnnouncementCache){ let path=default_announcement_cache_path(); if let Some(p)=path.parent(){let _=std::fs::create_dir_all(p);} let _=std::fs::write(&path,serde_json::to_string_pretty(cache).unwrap_or_default()); }
pub fn dismiss_announcement(id:&str){ let mut cache=load_announcement_cache(); let clean=id.trim().to_string(); if !cache.dismissed_ids.contains(&clean){cache.dismissed_ids.push(clean.clone());} if cache.active_announcement.as_ref().map(|a|a.id==clean).unwrap_or(false){cache.active_announcement=None;} save_announcement_cache(&cache); }
pub fn get_cached_announcement(current:&str)->Option<Announcement>{
    let cache=load_announcement_cache();
    if let Some(a)=&cache.active_announcement{ let v=serde_json::to_value(a).ok()?; if is_announcement_eligible(&v,current,&cache.dismissed_ids){return Some(a.clone());} } None
}
pub const DEFAULT_ANNOUNCEMENT_URL:&str="https://raw.githubusercontent.com/OpenSelena/open-nami/main/announcements.json";
pub fn fetch_announcement(current:&str)->Option<Announcement>{
    let cached=get_cached_announcement(current);
    let cache=load_announcement_cache();
    if now_ms()-cache.last_checked<6*60*60*1000 && cache.last_checked>0 { return cached; }
    let url=std::env::var("OPEN_NAMI_ANNOUNCEMENT_URL").ok().filter(|s|!s.trim().is_empty()).unwrap_or_else(||DEFAULT_ANNOUNCEMENT_URL.to_string());
    let client=reqwest::blocking::Client::builder().timeout(std::time::Duration::from_millis(2000)).build().ok()?;
    let resp=client.get(&url).header("User-Agent",format!("open-nami/{}",current)).send().ok()?;
    if !resp.status().is_success(){return cached;}
    let payload:serde_json::Value=resp.json().ok()?;
    let ann=parse_announcements_payload(&payload,current,&cache.dismissed_ids);
    let mut new_cache=cache.clone(); new_cache.last_checked=now_ms(); new_cache.active_announcement=ann.clone();
    save_announcement_cache(&new_cache);
    ann.or(cached)
}
pub fn fetch_and_dismiss_announcement(current:&str)->Option<Announcement>{
    let ann=fetch_announcement(current)?;
    dismiss_announcement(&ann.id);
    Some(ann)
}
#[cfg(test)] mod tests{ use super::*; #[test] fn semver(){ assert_eq!(compare_semver("1.7.0","1.7.1"),-1); assert_eq!(compare_semver("v2.0.0","1.9.9"),1); assert_eq!(compare_semver("1.0.0","1.0.0"),0); } #[test] fn elig(){ let v=serde_json::json!({"id":"a","title":"t","message":"m","maxVersion":"1.7.99"}); assert!(is_announcement_eligible(&v,"1.7.0",&[])); assert!(!is_announcement_eligible(&v,"1.9.8",&[])); } }