use crate::extractors::MediaItem;
use chrono::{DateTime, TimeZone, Utc};

#[derive(Debug,Clone,Default)] pub struct MediaFilterOptions{ pub since:Option<i64>, pub until:Option<i64>, pub limit:Option<u64>, pub reverse_chronological:bool, pub early_exit_threshold:Option<u32> }

pub fn parse_date_boundary_str(input:&str, boundary:&str)->Option<i64>{
    let t=input.trim(); if t.is_empty(){return None;}
    // relative Ns Nm Nh Nd Nw Ny
    if t.len()>=2 { let last=t.chars().last().unwrap(); if last.is_ascii_alphabetic() { let num:&str=&t[..t.len()-1]; if let Ok(amount)=num.trim().parse::<i64>(){ let mult=match last.to_ascii_lowercase(){ 's'=>1,'m'=>60,'h'=>3600,'d'=>86400,'w'=>604800,'y'=>31536000,_=>86400}; let now=Utc::now().timestamp(); return Some(now-amount*mult); } } }
    if t.chars().all(|c|c.is_ascii_digit()){
        if t.len()==4 { if let Ok(year)=t.parse::<i32>(){ if (1990..=2100).contains(&year){ let dt=if boundary=="until"{Utc.with_ymd_and_hms(year,12,31,23,59,59).single()}else{Utc.with_ymd_and_hms(year,1,1,0,0,0).single()}; return dt.map(|d|d.timestamp()); } } }
        if t.len()==8 { let year=t[0..4].parse::<i32>().ok()?; let mon=t[4..6].parse::<u32>().ok()?; let day=t[6..8].parse::<u32>().ok()?; let dt=if boundary=="until"{Utc.with_ymd_and_hms(year,mon,day,23,59,59).single()}else{Utc.with_ymd_and_hms(year,mon,day,0,0,0).single()}; return dt.map(|d|d.timestamp()); }
        if let Ok(num)=t.parse::<i64>(){ if num>4_000_000_000{return Some(num/1000);} if num>0{return Some(num);} }
        return None;
    }
    if t.len()==7 && t.as_bytes().get(4)==Some(&b'-') { let year=t[0..4].parse::<i32>().ok()?; let mon=t[5..7].parse::<u32>().ok()?; let dt=if boundary=="until"{ let (ny,nm)=if mon==12{(year+1,1)}else{(year,mon+1)}; Utc.with_ymd_and_hms(ny,nm,1,0,0,0).single().map(|d|d.timestamp()-1)}else{Utc.with_ymd_and_hms(year,mon,1,0,0,0).single().map(|d|d.timestamp())}; return dt; }
    if t.len()==10 && t.as_bytes().get(4)==Some(&b'-') { let y=t[0..4].parse::<i32>().ok()?; let m=t[5..7].parse::<u32>().ok()?; let d=t[8..10].parse::<u32>().ok()?; let dt=if boundary=="until"{Utc.with_ymd_and_hms(y,m,d,23,59,59).single()}else{Utc.with_ymd_and_hms(y,m,d,0,0,0).single()}; return dt.map(|x|x.timestamp()); }
    if let Ok(dt)=DateTime::parse_from_rfc3339(t){ return Some(dt.timestamp()); }
    if let Ok(dt)=DateTime::parse_from_str(t,"%Y-%m-%dT%H:%M:%S"){ return Some(dt.with_timezone(&Utc).timestamp()); }
    None
}
pub fn parse_date_boundary_opt(input:Option<&str>, boundary:&str)->Option<i64>{ input.and_then(|s|parse_date_boundary_str(s,boundary)) }
pub fn resolve_date_filter(input:Option<&str>)->(Option<String>,Option<String>){
    let t=match input{None=>return (None,None),Some(v)=>v.trim()}; if t.is_empty()||t.eq_ignore_ascii_case("all")||t.eq_ignore_ascii_case("none"){return (None,None);}
    if t.contains(".."){ let mut p=t.split(".."); return (p.next().map(|s|s.trim().to_string()).filter(|s|!s.is_empty()), p.next().map(|s|s.trim().to_string()).filter(|s|!s.is_empty())); }
    if t.contains(" - "){ let mut p=t.split(" - "); return (p.next().map(|s|s.trim().to_string()), p.next().map(|s|s.trim().to_string())); }
    if (t.len()==4&&t.chars().all(|c|c.is_ascii_digit()))||(t.len()==7&&t.as_bytes().get(4)==Some(&b'-')){ return (Some(t.to_string()),Some(t.to_string())); }
    (Some(t.to_string()),None)
}
pub fn parse_limit_str(input:Option<&str>)->Option<u64>{
    let t=input?.trim().to_lowercase(); if t.is_empty()||t=="all"||t=="none"||t=="0"{return None;}
    match t.parse::<i64>(){ Ok(n) if n>0=>Some(n as u64), _=>None }
}
pub fn parse_limit_num(input:Option<u64>)->Option<u64>{ input.filter(|n|*n>0) }
pub fn should_include_item(item:&MediaItem, filters:&MediaFilterOptions)->(bool,bool){
    let reverse= true; // default reverse chronological (struct default false avoided here: callers set via default_filter())
    let _=reverse;
    if let Some(date)=item.date{
        if let Some(u)=filters.until{ if date>u{return (false,false);} }
        if let Some(s)=filters.since{ if date<s{return (false,true);} }
    }
    (true,false)
}
pub fn default_filter()->MediaFilterOptions{ MediaFilterOptions{since:None,until:None,limit:None,reverse_chronological:true,early_exit_threshold:None} }
#[cfg(test)] mod tests{ use super::*; #[test] fn dates(){ assert!(parse_date_boundary_str("2024-05-01","since").is_some()); assert!(parse_date_boundary_str("2024","until").unwrap()>parse_date_boundary_str("2024","since").unwrap()); assert!(parse_date_boundary_str("7d","since").is_some()); assert_eq!(resolve_date_filter(Some("2021..2022")),(Some("2021".into()),Some("2022".into()))); assert_eq!(parse_limit_str(Some("0")),None); assert_eq!(parse_limit_str(Some("25")),Some(25)); } }