pub fn format_bytes(bytes:f64)->String{
    if !bytes.is_finite()||bytes<=0.0{return "0 B".into();}
    let units=["B","KB","MB","GB","TB"]; let mut v=bytes; let mut u=0;
    while v>=1024.0 && u<units.len()-1 { v/=1024.0; u+=1; }
    if v>=10.0||u==0 { format!("{} {}", v.round() as i64, units[u]) } else { format!("{:.1} {}", v, units[u]) }
}
pub fn format_duration(seconds:f64)->String{
    if !seconds.is_finite()||seconds<=0.0{return "0:00".into();}
    let s=seconds.round() as i64; let h=s/3600; let m=(s%3600)/60; let sec=s%60;
    if h>0 { format!("{}:{:02}:{:02}",h,m,sec) } else { format!("{}:{:02}",m,sec) }
}
pub fn truncate(text:&str,max:usize)->String{ if text.chars().count()>max { let s:String=text.chars().take(max.saturating_sub(1)).collect(); format!("{}…",s) } else { text.to_string() } }
pub fn shorten_path(filepath:&str, homedir:&str, max:usize)->String{
    let pretty=if filepath.starts_with(homedir){format!("~{}", &filepath[homedir.len()..])}else{filepath.to_string()};
    if pretty.len()<=max{return pretty;}
    let ext=pretty.rfind('.').filter(|i| pretty.len()-i<=6).map(|i|&pretty[i..]).unwrap_or("");
    format!("{}…{}", &pretty[..max.saturating_sub(ext.len()+1)], ext)
}
pub fn wrap_text(text:&str,width:usize)->Vec<String>{
    let mut lines=Vec::new(); let mut line=String::new();
    for word in text.split_whitespace(){ if line.is_empty(){line=word.to_string();} else if line.len()+1+word.len()<=width{line.push(' ');line.push_str(word);} else {lines.push(line);line=word.to_string();} }
    if !line.is_empty(){lines.push(line);} lines
}
#[derive(Debug,Clone,PartialEq)] pub enum ErrorCategory{ NotFound, AuthRequired, RateLimited, PrivateAccount, Generic }
#[derive(Debug,Clone)] pub struct ErrorClassification{ pub category:ErrorCategory, pub message:String, pub hint:String, pub inline_text:String }
pub fn classify_engine_error(raw:&str)->ErrorClassification{
    let lower=raw.to_lowercase();
    let rules:[(&[&str],ErrorCategory,&str,&str,&str);4]=[
        (&["notfounderror","could not be found","not found","user does not exist","profile not found"],ErrorCategory::NotFound,"profile or user could not be found","verify username spelling, or the profile may be private, deleted, or login-restricted.","not found or has no content"),
        (&["login","authrequired","redirect to login","checkpoint_required","challenge_required","bot verification"],ErrorCategory::AuthRequired,"login required to access this media","stories, highlights, and private accounts require active cookies in your cookies folder.","login cookies required"),
        (&["429","too many requests","rate limit","throttled"],ErrorCategory::RateLimited,"rate limit reached (HTTP 429)","the platform is temporarily throttling requests. Please wait a minute or use cookies.","rate limit reached (HTTP 429)"),
        (&["private"],ErrorCategory::PrivateAccount,"this account is private","valid cookies with an account that follows this user are required to download.","account is private"),
    ];
    for (toks,cat,msg,hint,inline) in &rules{ if toks.iter().any(|t| lower.contains(t)){ return ErrorClassification{category:cat.clone(),message:msg.to_string(),hint:hint.to_string(),inline_text:inline.to_string()}; } }
    let clean=raw.split(']').collect::<Vec<_>>().join("]").replace(|c| matches!(c,'['|']'),""); let clean=clean.trim_start_matches(|c| c==':'||c==' '||c=='-').trim().to_string();
    // strip bracketed prefixes like TS: replace [..] groups
    let mut out=String::new(); let mut depth=0i32; for ch in raw.chars(){ match ch{ '['=>depth+=1, ']'=>depth=depth.saturating_sub(1), _=>{ if depth==0{out.push(ch);} } } }
    let clean2=out.trim_start_matches(|c: char| c==':'||c.is_whitespace()||c=='-').trim().to_string();
    let _=clean;
    ErrorClassification{category:ErrorCategory::Generic,message:if clean2.is_empty(){"download failed".into()}else{clean2.clone()},hint:"check your internet connection or verify the profile URL.".into(),inline_text:if clean2.is_empty(){"download failed".into()}else{clean2}}
}
pub fn clean_inline_error(err:&str)->String{
    let lower=err.to_lowercase();
    for job in ["photos","videos","stories","highlights"]{ if lower.starts_with(&format!("[{}]",job)){ let rest=err[job.len()+2..].trim_start(); return format!("{}: {}",job,classify_engine_error(rest).inline_text); } }
    classify_engine_error(err).inline_text
}
#[cfg(test)] mod tests{ use super::*; #[test] fn f(){ assert_eq!(format_bytes(0.0),"0 B"); assert_eq!(format_bytes(1536.0),"1.5 KB"); assert_eq!(format_duration(3661.0),"1:01:01"); assert_eq!(classify_engine_error("HTTP 429 too many").category,ErrorCategory::RateLimited); } }