use std::collections::HashMap;
use std::path::{Path, PathBuf};
use crate::config::load_config;
use crate::parser::Platform;

pub fn parse_netscape_cookies(content:&str, filter_domain:Option<&str>)->HashMap<String,String>{
    let mut out=HashMap::new();
    for raw in content.lines(){
        let mut line=raw.trim(); if line.is_empty(){continue;}
        if let Some(rest)=line.strip_prefix("#HttpOnly_"){ line=rest; } else if line.starts_with('#'){continue;}
        let parts:Vec<&str>=line.split('\t').collect();
        if parts.len()>=7{
            let domain=parts[0].to_lowercase(); let name=parts[5]; let value=parts[6];
            if let Some(fd)=filter_domain{
                let clean=fd.to_lowercase().trim_start_matches('.').to_string();
                let ld=domain.trim_start_matches('.');
                let is_match=ld==clean || ld.ends_with(&format!(".{}",clean)) || (clean.ends_with(&format!(".{}",ld))&&ld.contains('.'));
                if !is_match{continue;}
            }
            if !name.is_empty(){ out.insert(name.to_string(),value.to_string()); }
        }
    }
    out
}
pub fn load_cookies_from_path(path:&Path, filter:Option<&str>)->HashMap<String,String>{
    match std::fs::read_to_string(path){ Ok(c)=>parse_netscape_cookies(&c,filter), Err(_)=>HashMap::new() }
}
pub fn format_cookie_header(cookies:&HashMap<String,String>)->String{ cookies.iter().map(|(k,v)|format!("{}={}",k,v)).collect::<Vec<_>>().join("; ") }

pub fn candidate_dirs()->Vec<PathBuf>{
    let home=dirs::home_dir().unwrap_or_default();
    vec![home.join(".open-nami").join("cookies"), home.join(".nami").join("cookies"), std::env::current_dir().unwrap_or_default().join("cookies")]
}
pub fn get_candidate_dirs(custom:Option<&str>)->Vec<PathBuf>{
    let mut dirs=Vec::new();
    let custom_str=custom.map(|s|s.to_string()).or_else(||std::env::var("OPEN_NAMI_COOKIES_DIR").ok()).or_else(||std::env::var("NAMI_COOKIES_DIR").ok()).or_else(||load_config().cookies_dir);
    if let Some(c)=custom_str{ if !c.trim().is_empty(){ let p=crate::paths::absolutize(&crate::paths::expand_path(c.trim())); dirs.push(p); } }
    for d in candidate_dirs(){ if !dirs.iter().any(|x|x==&d){dirs.push(d);} }
    dirs
}
pub fn find_cookie_file(platform:Platform, custom:Option<&str>)->Option<PathBuf>{
    let filenames:Vec<&str>=match platform{ Platform::Instagram=>vec!["instagram.com_cookies.txt"], Platform::Tiktok=>vec!["tiktok.com_cookies.txt"], Platform::Facebook=>vec!["facebook.com_cookies.txt","fb.com_cookies.txt"], Platform::X=>vec!["x.com_cookies.txt","twitter.com_cookies.txt"], Platform::Unknown=>vec![] };
    for dir in get_candidate_dirs(custom){ if !dir.exists(){continue;} for f in &filenames{ let p=dir.join(f); if let Ok(m)=std::fs::metadata(&p){ if m.len()>20{return Some(p);} } } }
    None
}
pub fn detect_available_cookies(custom:Option<&str>)->Vec<Platform>{ [Platform::Instagram,Platform::Tiktok,Platform::Facebook,Platform::X].iter().filter(|p|find_cookie_file(**p,custom).is_some()).cloned().collect() }

pub struct ResolvedCookie{ pub file_path:PathBuf, pub is_temporary:bool }
pub fn create_safe_cookie_copy(master:&Path)->Option<ResolvedCookie>{
    let user_temp=dirs::home_dir().unwrap_or_default().join(".open-nami").join("temp");
    let mut target=user_temp.clone();
    if std::fs::create_dir_all(&user_temp).is_err(){ target=std::env::temp_dir(); }
    #[cfg(unix)]{ use std::os::unix::fs::PermissionsExt; let _=std::fs::set_permissions(&target,std::fs::Permissions::from_mode(0o700)); }
    let ts=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d|d.as_millis()).unwrap_or(0);
    let randv:u64=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d|d.subsec_nanos() as u64).unwrap_or(0);
    let temp=target.join(format!("nami_cookie_{}_{}.txt",ts,randv));
    std::fs::copy(master,&temp).ok()?;
    #[cfg(unix)]{ use std::os::unix::fs::PermissionsExt; let _=std::fs::set_permissions(&temp,std::fs::Permissions::from_mode(0o600)); }
    Some(ResolvedCookie{file_path:temp,is_temporary:true})
}
impl ResolvedCookie{ pub fn cleanup(&self){ if self.is_temporary{ let _=std::fs::remove_file(&self.file_path); } } }
impl Drop for ResolvedCookie{ fn drop(&mut self){ self.cleanup(); } }

// ---- Browser bridge ----
#[derive(Debug,Clone)] pub struct DetectedBrowser{ pub id:String, pub name:String, pub profile_dir:String, pub available:bool, pub engine:String }
struct Candidate{ id:&'static str, name:&'static str, win:Vec<PathBuf>, mac:Vec<PathBuf>, linux:Vec<PathBuf>, engine:&'static str }
fn j(parts:&[&str])->PathBuf{ let mut p=PathBuf::new(); for part in parts{p.push(part);} p }
pub fn list_detected_browsers()->Vec<DetectedBrowser>{
    let home=dirs::home_dir().unwrap_or_default();
    let local=std::env::var("LOCALAPPDATA").ok().map(PathBuf::from).unwrap_or_else(||home.join("AppData").join("Local"));
    let roaming=std::env::var("APPDATA").ok().map(PathBuf::from).unwrap_or_else(||home.join("AppData").join("Roaming"));
    let cands:Vec<Candidate>=vec![
        Candidate{id:"chrome",name:"Google Chrome",win:vec![local.join("Google").join("Chrome").join("User Data")],mac:vec![j(&[home.to_string_lossy().as_ref(),"Library","Application Support","Google","Chrome"])],linux:vec![home.join(".config").join("google-chrome"),home.join(".var").join("app").join("com.google.Chrome").join("config").join("google-chrome"),home.join(".config").join("chromium"),home.join(".var").join("app").join("org.chromium.Chromium").join("config").join("chromium")],engine:"chrome"},
        Candidate{id:"edge",name:"Microsoft Edge",win:vec![local.join("Microsoft").join("Edge").join("User Data")],mac:vec![j(&[home.to_string_lossy().as_ref(),"Library","Application Support","Microsoft Edge"])],linux:vec![home.join(".config").join("microsoft-edge"),home.join(".var").join("app").join("com.microsoft.Edge").join("config").join("microsoft-edge")],engine:"edge"},
        Candidate{id:"brave",name:"Brave Browser",win:vec![local.join("BraveSoftware").join("Brave-Browser").join("User Data")],mac:vec![j(&[home.to_string_lossy().as_ref(),"Library","Application Support","BraveSoftware","Brave-Browser"])],linux:vec![home.join(".config").join("BraveSoftware").join("Brave-Browser"),home.join(".var").join("app").join("com.brave.Browser").join("config").join("BraveSoftware").join("Brave-Browser")],engine:"brave"},
        Candidate{id:"firefox",name:"Mozilla Firefox",win:vec![roaming.join("Mozilla").join("Firefox").join("Profiles"),roaming.join("Mozilla").join("Firefox")],mac:vec![j(&[home.to_string_lossy().as_ref(),"Library","Application Support","Firefox","Profiles"]),j(&[home.to_string_lossy().as_ref(),"Library","Application Support","Firefox"])],linux:vec![home.join(".config").join("mozilla").join("firefox"),home.join(".mozilla").join("firefox"),home.join(".var").join("app").join("org.mozilla.firefox").join(".mozilla").join("firefox")],engine:"firefox"},
        Candidate{id:"zen",name:"Zen Browser",win:vec![roaming.join("zen").join("Profiles"),roaming.join("zen")],mac:vec![j(&[home.to_string_lossy().as_ref(),"Library","Application Support","zen","Profiles"])],linux:vec![home.join(".var").join("app").join("app.zen_browser.zen").join(".zen"),home.join(".zen")],engine:"firefox"},
        Candidate{id:"helium",name:"Helium",win:vec![local.join("imput").join("Helium").join("User Data")],mac:vec![j(&[home.to_string_lossy().as_ref(),"Library","Application Support","net.imput.Helium"])],linux:vec![home.join(".config").join("helium"),home.join(".var").join("app").join("net.imput.Helium").join("config").join("helium")],engine:"chrome"},
        Candidate{id:"opera",name:"Opera",win:vec![roaming.join("Opera Software").join("Opera Stable")],mac:vec![j(&[home.to_string_lossy().as_ref(),"Library","Application Support","com.operasoftware.Opera"])],linux:vec![home.join(".config").join("opera"),home.join(".var").join("app").join("com.opera.Opera").join("config").join("opera")],engine:"opera"},
        Candidate{id:"vivaldi",name:"Vivaldi",win:vec![local.join("Vivaldi").join("User Data")],mac:vec![j(&[home.to_string_lossy().as_ref(),"Library","Application Support","Vivaldi"])],linux:vec![home.join(".config").join("vivaldi"),home.join(".var").join("app").join("com.vivaldi.Vivaldi").join("config").join("vivaldi")],engine:"vivaldi"},
        Candidate{id:"librewolf",name:"LibreWolf",win:vec![roaming.join("librewolf").join("Profiles")],mac:vec![j(&[home.to_string_lossy().as_ref(),"Library","Application Support","librewolf","Profiles"])],linux:vec![home.join(".librewolf"),home.join(".var").join("app").join("io.gitlab.librewolf-community").join(".librewolf")],engine:"firefox"},
        Candidate{id:"chromium",name:"Chromium",win:vec![local.join("Chromium").join("User Data")],mac:vec![j(&[home.to_string_lossy().as_ref(),"Library","Application Support","Chromium"])],linux:vec![home.join(".config").join("chromium"),home.join(".snap").join("chromium").join("common").join("chromium")],engine:"chrome"},
    ];
    cands.into_iter().map(|c|{
        #[cfg(target_os="windows")] let dirs=&c.win;
        #[cfg(target_os="macos")] let dirs=&c.mac;
        #[cfg(not(any(target_os="windows",target_os="macos")))] let dirs=&c.linux;
        let existing=dirs.iter().find(|d|d.exists()).cloned();
        DetectedBrowser{id:c.id.to_string(),name:c.name.to_string(),profile_dir:existing.as_ref().map(|p|p.to_string_lossy().to_string()).unwrap_or_else(||dirs.get(0).map(|p|p.to_string_lossy().to_string()).unwrap_or_default()),available:existing.is_some(),engine:c.engine.to_string()}
    }).collect()
}
fn run_cmd(program:&str,args:&[&str])->String{
    match std::process::Command::new(program).args(args).output(){ Ok(o)=>String::from_utf8_lossy(&o.stdout).to_string(), Err(_)=>String::new() }
}
pub fn map_token_to_browser_id(token:&str)->Option<(&'static str,&'static str,&'static str)>{
    let l=token.to_lowercase();
    if l.contains("zen"){Some(("zen","Zen Browser","firefox"))}
    else if l.contains("librewolf"){Some(("librewolf","LibreWolf","firefox"))}
    else if l.contains("waterfox"){Some(("firefox","Waterfox","firefox"))}
    else if l.contains("helium")||l.contains("imput"){Some(("helium","Helium","chrome"))}
    else if l.contains("brave"){Some(("brave","Brave Browser","brave"))}
    else if l.contains("edge")||l.contains("msedge"){Some(("edge","Microsoft Edge","edge"))}
    else if l.contains("vivaldi"){Some(("vivaldi","Vivaldi","vivaldi"))}
    else if l.contains("opera"){Some(("opera","Opera","opera"))}
    else if l.contains("firefox")||l.contains("mozilla"){Some(("firefox","Mozilla Firefox","firefox"))}
    else if l.contains("chromium"){Some(("chromium","Chromium","chrome"))}
    else if l.contains("chrome"){Some(("chrome","Google Chrome","chrome"))}
    else{None}
}
pub fn detect_system_default_browser()->Option<DetectedBrowser>{
    let mut identity:Option<(String,String,String,String)>=None; // id,name,engine,profile
    #[cfg(target_os="linux")]
    {
        let out=run_cmd("xdg-settings",&["get","default-web-browser"]);
        let token=out.trim().to_string();
        if !token.is_empty(){ if let Some((id,name,eng))=map_token_to_browser_id(&token){ identity=Some((id.into(),name.into(),eng.into(),String::new())); } }
        if identity.is_none(){
            // try mimeapps
            let home=dirs::home_dir().unwrap_or_default();
            for p in [home.join(".config").join("mimeapps.list"), home.join(".local").join("share").join("applications").join("mimeapps.list")]{
                if let Ok(content)=std::fs::read_to_string(&p){ for line in content.lines(){ if line.contains("x-scheme-handler/http="){ let v=line.split('=').nth(1).unwrap_or(""); let first=v.split(';').next().unwrap_or(""); if let Some((id,name,eng))=map_token_to_browser_id(first){ identity=Some((id.into(),name.into(),eng.into(),String::new())); } break; } } }
            }
        }
    }
    #[cfg(target_os="macos")]
    {
        let out=run_cmd("defaults",&["read","com.apple.LaunchServices","com.apple.launchservices.secure"]);
        if let Some((id,name,eng))=map_token_to_browser_id(&out){ identity=Some((id.into(),name.into(),eng.into(),String::new())); }
    }
    #[cfg(target_os="windows")]
    {
        let out=run_cmd("reg",&["query",r"HKCU\Software\Microsoft\Windows\Shell\Associations\UrlAssociations\http\UserChoice","/v","ProgId"]);
        if let Some((id,name,eng))=map_token_to_browser_id(&out){ identity=Some((id.into(),name.into(),eng.into(),String::new())); }
    }
    let all=list_detected_browsers();
    if let Some((id,name,eng,_)) = identity{
        if let Some(m)=all.iter().find(|b|b.id==id){ return Some(m.clone()); }
        return Some(DetectedBrowser{id,name,profile_dir:String::new(),available:false,engine:eng});
    }
    all.into_iter().find(|b|b.available)
}
pub fn find_gecko_profile_dir(base:&str)->Option<PathBuf>{
    let basep=Path::new(base); if !basep.exists(){return None;}
    if basep.join("cookies.sqlite").exists(){return Some(basep.to_path_buf());}
    let ini=basep.join("profiles.ini");
    if ini.exists(){
        if let Ok(content)=std::fs::read_to_string(&ini){
            let (mut default_path,mut first_path,mut cur,mut cur_def)=(None::<String>,None::<String>,None::<String>,false);
            for line in content.lines(){ let t=line.trim();
                if t.starts_with('['){ if let Some(c)=cur.clone(){ if cur_def&&default_path.is_none(){default_path=Some(c.clone());} if first_path.is_none(){first_path=Some(c);} } cur=None; cur_def=false; }
                else if let Some(p)=t.strip_prefix("Path="){cur=Some(p.trim().to_string());}
                else if t=="Default=1"{cur_def=true;}
            }
            if let Some(c)=cur{ if cur_def&&default_path.is_none(){default_path=Some(c.clone());} if first_path.is_none(){first_path=Some(c);} }
            if let Some(rel)=default_path.or(first_path){ let full=if Path::new(&rel).is_absolute(){PathBuf::from(&rel)}else{basep.join(&rel)}; if full.join("cookies.sqlite").exists(){return Some(full);} }
        }
    }
    if let Ok(rd)=std::fs::read_dir(basep){
        let mut entries:Vec<_>=rd.flatten().filter(|e|e.path().is_dir()).collect();
        entries.sort_by_key(|e|{ let n=e.file_name().to_string_lossy().to_lowercase(); if n.contains("default-release"){0}else if n.contains("default"){1}else{2} });
        for e in entries{ let f=e.path(); if f.join("cookies.sqlite").exists(){return Some(f);} }
    }
    None
}
pub fn extract_gecko_cookies_to_netscape(profile_dir:&Path, platform_domains:&[&str])->Option<String>{
    let sqlite_file=profile_dir.join("cookies.sqlite"); if !sqlite_file.exists(){return None;}
    let ts=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d|d.as_millis()).unwrap_or(0);
    let temp_db=std::env::temp_dir().join(format!("open_nami_gecko_{}_{}.sqlite",ts,std::process::id()));
    let _=std::fs::copy(&sqlite_file,&temp_db);
    let src_wal=PathBuf::from(format!("{}-wal",sqlite_file.to_string_lossy())); if src_wal.exists(){ let _=std::fs::copy(&src_wal,PathBuf::from(format!("{}-wal",temp_db.to_string_lossy()))); }
    let result=(||{
        let conn=rusqlite::Connection::open(&temp_db).ok()?;
        let where_clause=platform_domains.iter().map(|_|"host LIKE ?").collect::<Vec<_>>().join(" OR ");
        let query=format!("SELECT host, path, isSecure, expiry, name, value, isHttpOnly FROM moz_cookies {}", if where_clause.is_empty(){String::new()}else{format!("WHERE {}",where_clause)});
        let mut stmt=conn.prepare(&query).ok()?;
        let rows=stmt.query_map(rusqlite::params_from_iter(platform_domains.iter()),|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,i64>(2)?,r.get::<_,i64>(3)?,r.get::<_,String>(4)?,r.get::<_,String>(5)?,r.get::<_,i64>(6)?))).ok()?;
        let mut lines=vec!["# Netscape HTTP Cookie File".to_string()];
        for row in rows.flatten(){ let (host,path,is_sec,expiry,name,value,http_only)=row; let domain=if http_only!=0{format!("#HttpOnly_{}",host)}else{host.clone()}; let sub=if host.starts_with('.'){"TRUE"}else{"FALSE"}; let p=if path.is_empty(){"/".to_string()}else{path}; let sec=if is_sec!=0{"TRUE"}else{"FALSE"}; let exp=if expiry>10_000_000_000_000{expiry/1_000_000}else if expiry>100_000_000_000{expiry/1000}else{expiry}; lines.push(format!("{}\t{}\t{}\t{}\t{}\t{}\t{}",domain,sub,p,sec,exp,name,value)); }
        if lines.len()<=1{None}else{Some(lines.join("\n")+"\n")}
    })();
    let _=std::fs::remove_file(&temp_db); let _=std::fs::remove_file(PathBuf::from(format!("{}-wal",temp_db.to_string_lossy()))); let _=std::fs::remove_file(PathBuf::from(format!("{}-shm",temp_db.to_string_lossy())));
    result
}
pub fn resolve_browser_cookie_arg(browser:Option<&str>)->Option<String>{
    let raw=browser?.trim(); if raw.is_empty()||raw.eq_ignore_ascii_case("none"){return None;}
    let lower=raw.to_lowercase();
    if lower=="auto"{ let d=detect_system_default_browser()?; return resolve_browser_cookie_arg(Some(&d.id)); }
    if lower=="helium"{ let all=list_detected_browsers(); if let Some(h)=all.iter().find(|b|b.id=="helium"){ if !h.profile_dir.is_empty(){return Some(format!("chrome:{}",h.profile_dir));} } return Some("chrome".into()); }
    if lower=="zen"||lower=="librewolf"{ let all=list_detected_browsers(); if let Some(g)=all.iter().find(|b|b.id==lower){ if let Some(gd)=find_gecko_profile_dir(&g.profile_dir){return Some(format!("firefox:{}",gd.to_string_lossy()));} if !g.profile_dir.is_empty(){return Some(format!("firefox:{}",g.profile_dir));} } return Some("firefox".into()); }
    Some(raw.to_string())
}
pub fn export_cookies_for_platform(browser_id:&str, platform:&str, dest:&Path)->bool{
    let all=list_detected_browsers();
    let browser=if browser_id.eq_ignore_ascii_case("auto"){ detect_system_default_browser().filter(|b|b.available).or_else(||all.iter().find(|b|b.available).cloned()) } else { all.iter().find(|b|b.id.eq_ignore_ascii_case(browser_id)).cloned() };
    let Some(browser)=browser else{return false;};
    if !browser.available||browser.profile_dir.is_empty(){return false;}
    if browser.engine=="firefox"{
        let Some(profile)=find_gecko_profile_dir(&browser.profile_dir) else{return false;};
        let domains:Vec<String>=match platform.to_lowercase().as_str(){ "instagram"=>vec!["%instagram.com%".into()], "tiktok"=>vec!["%tiktok.com%".into()], "facebook"=>vec!["%facebook.com%".into()], "x"|"twitter"=>vec!["%x.com%".into(),"%twitter.com%".into()], other=>vec![format!("%{}%",other)] };
        let refs:Vec<&str>=domains.iter().map(|s|s.as_str()).collect();
        let Some(data)=extract_gecko_cookies_to_netscape(&profile,&refs) else{return false;};
        if let Some(parent)=dest.parent(){let _=std::fs::create_dir_all(parent);}
        if std::fs::write(dest,&data).is_err(){return false;}
        #[cfg(unix)]{ use std::os::unix::fs::PermissionsExt; let _=std::fs::set_permissions(dest,std::fs::Permissions::from_mode(0o600)); }
        return true;
    }
    false
}
pub fn create_browser_cookie_copy(platform:Platform, raw_pref:&str)->Option<ResolvedCookie>{
    if platform==Platform::Unknown||raw_pref.is_empty()||raw_pref.eq_ignore_ascii_case("none"){return None;}
    let root=std::env::temp_dir();
    let ts=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d|d.as_millis()).unwrap_or(0);
    let dir=root.join(format!("open-nami-cookies-{}-{}",ts,std::process::id()));
    std::fs::create_dir_all(&dir).ok()?;
    let file=dir.join(format!("cookie-{}-{}.txt",platform.as_str(),ts));
    if export_cookies_for_platform(raw_pref,platform.as_str(),&file){
        #[cfg(unix)]{ use std::os::unix::fs::PermissionsExt; let _=std::fs::set_permissions(&file,std::fs::Permissions::from_mode(0o600)); }
        // wrap: cleanup removes dir via file parent in Drop? simpler: remove file only; dir removed best effort in cleanup override not possible, store file and delete parent in cleanup below via parent() hack: ResolvedCookie cleanup only file; also try remove parent if empty in Drop manual? Accept leftover empty dir cleanup:
        let rc=ResolvedCookie{file_path:file.clone(),is_temporary:true};
        return Some(rc);
    }
    let _=std::fs::remove_dir_all(&dir); None
}
#[cfg(test)] mod tests{ use super::*;
 #[test] fn parse(){ let c="# Netscape\n.instagram.com\tTRUE\t/\tTRUE\t0\tsessionid\tabc\n.other.com\tTRUE\t/\tFALSE\t0\tx\ty\n"; let m=parse_netscape_cookies(c,Some("instagram.com")); assert_eq!(m.get("sessionid").map(|s|s.as_str()),Some("abc")); assert!(!m.contains_key("x")); }
 #[test] fn domain_boundary(){ let c=".evilinstagram.com\tTRUE\t/\tFALSE\t0\ta\tb\ninstagram.com\tTRUE\t/\tFALSE\t0\tc\td\n"; let m=parse_netscape_cookies(c,Some("instagram.com")); assert!(m.contains_key("c")); assert!(!m.contains_key("a")); }
}