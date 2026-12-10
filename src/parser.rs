use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform { Instagram, Tiktok, Facebook, X, Unknown }
impl Platform {
    pub fn as_str(&self) -> &'static str { match self { Platform::Instagram=>"instagram", Platform::Tiktok=>"tiktok", Platform::Facebook=>"facebook", Platform::X=>"x", Platform::Unknown=>"unknown" } }
    pub fn supported(&self) -> Option<SupportedPlatform> { match self { Platform::Instagram=>Some(SupportedPlatform::Instagram), Platform::Tiktok=>Some(SupportedPlatform::Tiktok), Platform::Facebook=>Some(SupportedPlatform::Facebook), Platform::X=>Some(SupportedPlatform::X), Platform::Unknown=>None } }
    pub fn from_str(s:&str)->Option<Self>{ match s.trim().to_lowercase().as_str(){ "instagram"|"ig"=>Some(Platform::Instagram), "tiktok"|"tt"=>Some(Platform::Tiktok), "facebook"|"fb"=>Some(Platform::Facebook), "x"|"twitter"=>Some(Platform::X), _=>None } }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all="lowercase")]
pub enum SupportedPlatform { Instagram, Tiktok, Facebook, X }
impl SupportedPlatform { pub fn as_str(&self)->&'static str{ match self{ SupportedPlatform::Instagram=>"instagram", SupportedPlatform::Tiktok=>"tiktok", SupportedPlatform::Facebook=>"facebook", SupportedPlatform::X=>"x"} } pub fn from_str_pub(s:&str)->Option<Self>{ Platform::from_str(s).and_then(|p|p.supported()) } pub fn from_str(s:&str)->Option<Self>{ Self::from_str_pub(s) } }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParsedProfile { pub platform: Platform, pub username: String, #[serde(rename="cleanUrl")] pub clean_url: String, #[serde(rename="rawInput")] pub raw_input: String }

pub fn is_windows_reserved(s:&str)->bool{ let l=s.to_lowercase(); matches!(l.as_str(),"con"|"prn"|"aux"|"nul") || (l.len()>=4 && (l.starts_with("com")||l.starts_with("lpt")) && l[3..].chars().all(|c|c.is_ascii_digit()) && l[3..].len()==1) || l.split('.').next().map(|p| matches!(p,"con"|"prn"|"aux"|"nul")).unwrap_or(false) || { let p=l.split('.').next().unwrap_or(""); (p.starts_with("com")||p.starts_with("lpt")) && p.len()==4 && p[3..].chars().all(|c|c.is_ascii_digit()) } }

pub fn sanitize_username(username:&str)->String{
    let cleaned: String = username.chars().map(|c| if c=='<'||c=='>'||c==':'||c=='"'||c=='/'||c=='\\'||c=='|'||c=='?'||c=='*'||(c as u32)<0x20 {'_'} else {c}).collect();
    let trimmed = cleaned.trim().trim_matches(|c| c=='.'||c==' ').to_string();
    let prefixed = if is_windows_reserved(&trimmed) { format!("_{}", trimmed) } else { trimmed };
    let sliced: String = prefixed.chars().take(120).collect();
    if sliced.is_empty() { "unknown".to_string() } else { sliced }
}
pub fn build_profile_url(platform:SupportedPlatform, username:&str)->String{
    let clean = username.trim().trim_start_matches('@').trim_matches(|c| c=='.'||c==' ');
    match platform { SupportedPlatform::Instagram=>format!("https://www.instagram.com/{}/",clean), SupportedPlatform::Tiktok=>format!("https://www.tiktok.com/@{}",clean), SupportedPlatform::Facebook=>format!("https://www.facebook.com/{}",clean), SupportedPlatform::X=>format!("https://x.com/{}",clean) }
}
pub fn build_canonical_profile(platform:SupportedPlatform, username:&str, raw_input:Option<&str>)->ParsedProfile{
    let clean = username.trim().trim_start_matches('@').trim_matches(|c| c=='.'||c==' ');
    ParsedProfile{ platform: match platform{SupportedPlatform::Instagram=>Platform::Instagram,SupportedPlatform::Tiktok=>Platform::Tiktok,SupportedPlatform::Facebook=>Platform::Facebook,SupportedPlatform::X=>Platform::X}, username: sanitize_username(clean), clean_url: build_profile_url(platform,clean), raw_input: raw_input.unwrap_or(clean).to_string() }
}
pub fn is_bare_username(input:&str)->bool{
    let t=input.trim(); if t.is_empty(){return false;}
    if t.to_lowercase().starts_with("http://")||t.to_lowercase().starts_with("https://"){return false;}
    if t.chars().any(|c| c=='/'||c=='\\'||c==':'||c.is_whitespace()){return false;}
    let user=t.strip_prefix('@').unwrap_or(t); if user.is_empty(){return false;}
    if !user.chars().all(|c| c.is_ascii_alphanumeric()||c=='.'||c=='_'||c=='-'){return false;}
    if !user.chars().any(|c| c.is_ascii_alphanumeric()){return false;}
    let cleaned=user.trim_matches(|c| c=='.'||c==' ');
    !cleaned.is_empty() && cleaned.chars().any(|c| c.is_ascii_alphanumeric())
}

pub fn parse_profile_input(input:&str)->ParsedProfile{
    let trimmed=input.trim();
    if trimmed.is_empty(){ return ParsedProfile{platform:Platform::Unknown,username:String::new(),clean_url:String::new(),raw_input:input.to_string()}; }
    // prefix shortcuts
    if let Some(colon)=trimmed.find(':'){
        let (pre,rest)=trimmed.split_at(colon); let user=&rest[1..];
        if !user.is_empty() && !user.contains(char::is_whitespace) && !user.contains('/') {
            if let Some(p)=Platform::from_str(pre){ if let Some(sp)=p.supported(){ return build_canonical_profile(sp,user,Some(input)); } }
        }
    }
    let mut candidate=trimmed.to_string();
    let low=candidate.to_lowercase();
    if !(low.starts_with("http://")||low.starts_with("https://")) {
        if ["instagram.com","tiktok.com","facebook.com","fb.watch","fb.com","x.com","twitter.com"].iter().any(|d| low.contains(d)) { candidate=format!("https://{}",candidate); }
    }
    if let Ok(url)=url::Url::parse(&candidate){
        let host_raw=url.host_str().unwrap_or("").to_lowercase();
        let host=host_raw.strip_prefix("www.").unwrap_or(&host_raw).to_string();
        let host=host.strip_prefix("m.").unwrap_or(&host).to_string();
        let pathname=url.path().trim_end_matches('/');
        let parts: Vec<&str>=pathname.split('/').filter(|s|!s.is_empty()).collect();
        if host.contains("tiktok.com"){
            let user_part=parts.get(0).copied().unwrap_or(""); let username=user_part.strip_prefix('@').unwrap_or(user_part);
            if !username.is_empty(){ return ParsedProfile{platform:Platform::Tiktok,username:sanitize_username(username),clean_url:format!("https://www.tiktok.com/@{}",username),raw_input:input.to_string()}; }
        }
        if host.contains("instagram.com"){
            let first=parts.get(0).copied().unwrap_or("");
            let reserved=["p","reel","reels","tv","stories","explore","direct","accounts"];
            if !first.is_empty() && !reserved.contains(&first.to_lowercase().as_str()){
                let username=first.strip_prefix('@').unwrap_or(first);
                return ParsedProfile{platform:Platform::Instagram,username:sanitize_username(username),clean_url:format!("https://www.instagram.com/{}/",username),raw_input:input.to_string()};
            }
        }
        if host.contains("facebook.com")||host=="fb.com"{
            let first=parts.get(0).copied().unwrap_or("").to_lowercase();
            if first=="profile.php"{
                if let Some(id)=url.query_pairs().find(|(k,_)|k=="id").map(|(_,v)|v.to_string()){
                    return ParsedProfile{platform:Platform::Facebook,username:sanitize_username(&id),clean_url:format!("https://www.facebook.com/profile.php?id={}",id),raw_input:input.to_string()};
                }
            } else if first=="people" && parts.len()>1 {
                return ParsedProfile{platform:Platform::Facebook,username:sanitize_username(parts[1]),clean_url:format!("https://www.facebook.com/people/{}",parts[1]),raw_input:input.to_string()};
            } else if first=="reel" && parts.len()>1 {
                let reel_id:String=parts[1].chars().filter(|c| c.is_ascii_alphanumeric()||*c=='_'||*c=='-').collect();
                return ParsedProfile{platform:Platform::Facebook,username:sanitize_username(&format!("reel_{}",reel_id)),clean_url:format!("https://www.facebook.com/reel/{}",reel_id),raw_input:input.to_string()};
            } else if !first.is_empty() {
                let reserved=["watch","videos","reel","groups","pages","events","photo"];
                if !reserved.contains(&first.as_str()){
                    let u=parts[0];
                    return ParsedProfile{platform:Platform::Facebook,username:sanitize_username(u),clean_url:format!("https://www.facebook.com/{}",u),raw_input:input.to_string()};
                }
            }
        }
        if host=="fb.watch" && !parts.is_empty(){
            let wid:String=parts[0].chars().filter(|c| c.is_ascii_alphanumeric()||*c=='_'||*c=='-').collect();
            return ParsedProfile{platform:Platform::Facebook,username:sanitize_username(&format!("watch_{}",wid)),clean_url:format!("https://fb.watch/{}",wid),raw_input:input.to_string()};
        }
        if host.contains("x.com")||host.contains("twitter.com"){
            if parts.len()>=3 && parts[0].eq_ignore_ascii_case("i") && parts[1].eq_ignore_ascii_case("history") && parts[2].eq_ignore_ascii_case("likes"){
                return ParsedProfile{platform:Platform::X,username:"i_history_likes".into(),clean_url:"https://x.com/i/history/likes".into(),raw_input:input.to_string()};
            }
            if parts.len()>=2 && parts[0].eq_ignore_ascii_case("i") && parts[1].eq_ignore_ascii_case("bookmarks"){
                return ParsedProfile{platform:Platform::X,username:"i_bookmarks".into(),clean_url:"https://x.com/i/bookmarks".into(),raw_input:input.to_string()};
            }
            let first=parts.get(0).copied().unwrap_or("");
            let reserved=["home","explore","notifications","messages","i","settings"];
            if !first.is_empty() && !reserved.contains(&first.to_lowercase().as_str()){
                let username=first.strip_prefix('@').unwrap_or(first);
                let is_likes=parts.get(1).map(|s|s.eq_ignore_ascii_case("likes")).unwrap_or(false);
                return ParsedProfile{platform:Platform::X,username:sanitize_username(username),clean_url:if is_likes{format!("https://x.com/{}/likes",username)}else{format!("https://x.com/{}",username)},raw_input:input.to_string()};
            }
        }
    }
    if is_bare_username(trimmed){
        let raw=trimmed.strip_prefix('@').unwrap_or(trimmed);
        let user=raw.trim_matches(|c| c=='.'||c==' ');
        return ParsedProfile{platform:Platform::Unknown,username:user.to_string(),clean_url:String::new(),raw_input:input.to_string()};
    }
    ParsedProfile{platform:Platform::Unknown,username:String::new(),clean_url:String::new(),raw_input:input.to_string()}
}

#[cfg(test)] mod tests{ use super::*;
 #[test] fn urls(){ assert_eq!(parse_profile_input("https://www.instagram.com/natgeo/").username,"natgeo"); assert_eq!(parse_profile_input("tt:zachking").platform,Platform::Tiktok); assert_eq!(parse_profile_input("@creator").platform,Platform::Unknown); assert_eq!(parse_profile_input("https://x.com/elonmusk/likes").clean_url,"https://x.com/elonmusk/likes"); assert_eq!(parse_profile_input("https://fb.watch/abc123XYZ").username,"watch_abc123XYZ"); assert_eq!(parse_profile_input("https://www.facebook.com/reel/12345").username,"reel_12345"); }
 #[test] fn sanitize(){ assert_eq!(sanitize_username("a/b:c"),"a_b_c"); assert_eq!(sanitize_username("CON"),"_CON"); assert_eq!(sanitize_username(""),"unknown"); }
}