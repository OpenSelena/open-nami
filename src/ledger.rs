use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};
use crate::paths::{resolve_download_base_dir, get_db_path};
use crate::parser::{build_profile_url, SupportedPlatform};

#[derive(Debug,Clone,Serialize,Deserialize)] pub struct MediaRecord{ pub id:String, pub platform:String, pub author:String, pub url:String, pub filename:String, #[serde(rename="filePath")] pub file_path:String, #[serde(rename="downloadedAt")] pub downloaded_at:String }
#[derive(Debug,Clone,Serialize,Deserialize)] pub struct CheckpointRecord{ pub platform:String, pub username:String, #[serde(rename="targetDir")] pub target_dir:String, pub cursors:HashMap<String,String>, #[serde(rename="updatedAt")] pub updated_at:String }
#[derive(Debug,Clone,Serialize,Deserialize)] pub struct TrackedProfileRecord{ pub platform:String, pub username:String, #[serde(rename="profileUrl")] pub profile_url:String, #[serde(rename="targetDir")] pub target_dir:String, pub choice:String, #[serde(rename="lastPulledAt")] pub last_pulled_at:String, #[serde(rename="mediaCount")] pub media_count:i64, #[serde(skip_serializing_if="Option::is_none")] pub status:Option<String> }

pub fn escape_sqlite_like(input:&str)->String{ let mut s=String::new(); for c in input.chars(){ if c=='%'||c=='_'||c=='\\'{s.push('\\');} s.push(c);} s }
fn matches_stem_or_exact(candidate:&str,target_lower:&str)->bool{
    let lower=candidate.to_lowercase(); if lower==target_lower{return true;}
    if let Some(rest)=lower.strip_prefix(&format!("{}.",target_lower)){ return !rest.is_empty()&&!rest.contains('.'); } false
}
fn matches_scoped_record(id:Option<&str>,filename:Option<&str>,id_lower:&str)->bool{
    if let Some(rec)=id{ let r=rec.to_lowercase(); if r==id_lower{return true;} if let Some(pos)=r.rfind(':'){ if matches_stem_or_exact(&r[pos+1..],id_lower){return true;} } }
    if let Some(f)=filename{ return matches_stem_or_exact(f,id_lower); } false
}
pub fn now_iso()->String{ chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis,true) }

pub struct MediaLedger{ conn: Mutex<Connection>, resolved_path: PathBuf, last_disk_sync_ms: Mutex<u64> }
impl MediaLedger{
    pub fn new_default()->Self{ Self::new(None) }
    pub fn new(db_path:Option<PathBuf>)->Self{
        let resolved=db_path.unwrap_or_else(get_db_path);
        let conn=if resolved.to_string_lossy()==":memory:"{ Connection::open_in_memory().expect("memory db") } else {
            if let Some(p)=resolved.parent(){ let _=std::fs::create_dir_all(p); }
            match Connection::open(&resolved){ Ok(c)=>{ let _=c.execute_batch("PRAGMA journal_mode=WAL; PRAGMA busy_timeout=5000;"); c }, Err(_)=>Connection::open_in_memory().expect("fallback db") }
        };
        let ledger=MediaLedger{conn:Mutex::new(conn),resolved_path:resolved,last_disk_sync_ms:Mutex::new(0)};
        ledger.init_tables(); ledger
    }
    pub fn in_memory()->Self{ Self::new(Some(PathBuf::from(":memory:"))) }
    fn init_tables(&self){ let c=self.conn.lock().unwrap(); let _=c.execute_batch("
      CREATE TABLE IF NOT EXISTS media_ledger (id TEXT PRIMARY KEY COLLATE NOCASE, platform TEXT COLLATE NOCASE, author TEXT COLLATE NOCASE, url TEXT, filename TEXT, file_path TEXT, downloaded_at TEXT);
      CREATE TABLE IF NOT EXISTS checkpoints (key TEXT PRIMARY KEY, platform TEXT, username TEXT, target_dir TEXT, cursors_json TEXT, updated_at TEXT);
      CREATE TABLE IF NOT EXISTS tracked_profiles (platform TEXT NOT NULL, username TEXT NOT NULL, profile_url TEXT NOT NULL, target_dir TEXT NOT NULL, choice TEXT NOT NULL, last_pulled_at TEXT NOT NULL, media_count INTEGER DEFAULT 0, status TEXT, PRIMARY KEY (platform, username));
      CREATE TABLE IF NOT EXISTS untracked_profiles (platform TEXT NOT NULL, username TEXT NOT NULL, untracked_at TEXT NOT NULL, PRIMARY KEY (platform, username));
      CREATE TABLE IF NOT EXISTS disk_sync_meta (key TEXT PRIMARY KEY, value TEXT);"); }
    pub fn has_media(&self,id:&str,platform:Option<&str>,username:Option<&str>)->bool{
        if id.is_empty(){return false;}
        let c=self.conn.lock().unwrap();
        if let (Some(p),Some(u))=(platform,username){
            let escaped=escape_sqlite_like(id);
            let compound=format!("{}:{}:{}",p.to_lowercase(),u.to_lowercase(),id);
            let like1=format!("%:{}",escaped); let like2=format!("%:{}.%",escaped); let like3=format!("{}.%",escaped);
            let mut stmt=c.prepare("SELECT id, filename FROM media_ledger WHERE platform=? COLLATE NOCASE AND author=? COLLATE NOCASE AND (id=? COLLATE NOCASE OR id=? COLLATE NOCASE OR id LIKE ? ESCAPE '\\' OR id LIKE ? ESCAPE '\\' OR filename=? COLLATE NOCASE OR filename LIKE ? ESCAPE '\\')").unwrap();
            let rows=stmt.query_map(params![p,u,id,compound,like1,like2,id,like3],|r|Ok((r.get::<_,Option<String>>(0)?,r.get::<_,Option<String>>(1)?)));
            if let Ok(rows)=rows{ let idl=id.to_lowercase(); for row in rows.flatten(){ if matches_scoped_record(row.0.as_deref(),row.1.as_deref(),&idl){return true;} } }
            return false;
        }
        if let Some(p)=platform{ return c.query_row("SELECT 1 FROM media_ledger WHERE id=? COLLATE NOCASE AND platform=? COLLATE NOCASE",params![id,p],|_|Ok(())).optional().unwrap_or(None).is_some(); }
        c.query_row("SELECT 1 FROM media_ledger WHERE id=? COLLATE NOCASE",params![id],|_|Ok(())).optional().unwrap_or(None).is_some()
    }
    pub fn record_media(&self,m:&MediaRecord){ let c=self.conn.lock().unwrap(); let _=c.execute("INSERT OR REPLACE INTO media_ledger (id,platform,author,url,filename,file_path,downloaded_at) VALUES (?,?,?,?,?,?,?)",params![m.id,m.platform,m.author,m.url,m.filename,m.file_path,m.downloaded_at]); }
    pub fn record_media_batch(&self,records:&[MediaRecord]){ if records.is_empty(){return;} let mut c=self.conn.lock().unwrap(); let tx=c.transaction().unwrap(); { let mut stmt=tx.prepare("INSERT OR REPLACE INTO media_ledger (id,platform,author,url,filename,file_path,downloaded_at) VALUES (?,?,?,?,?,?,?)").unwrap(); for m in records{ let _=stmt.execute(params![m.id,m.platform,m.author,m.url,m.filename,m.file_path,m.downloaded_at]); } } let _=tx.commit(); }
    pub fn save_checkpoint(&self,cp:&CheckpointRecord){ let key=format!("{}:{}",cp.platform.to_lowercase(),cp.username.to_lowercase()); let c=self.conn.lock().unwrap(); let _=c.execute("INSERT OR REPLACE INTO checkpoints (key,platform,username,target_dir,cursors_json,updated_at) VALUES (?,?,?,?,?,?)",params![key,cp.platform,cp.username,cp.target_dir,serde_json::to_string(&cp.cursors).unwrap_or_default(),cp.updated_at]); }
    pub fn get_checkpoint(&self,platform:&str,username:&str)->Option<CheckpointRecord>{ let key=format!("{}:{}",platform.to_lowercase(),username.to_lowercase()); let c=self.conn.lock().unwrap(); c.query_row("SELECT platform,username,target_dir,cursors_json,updated_at FROM checkpoints WHERE key=?",params![key],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?,r.get::<_,String>(4)?))).optional().ok().flatten().map(|(p,u,t,cj,ua)|CheckpointRecord{platform:p,username:u,target_dir:t,cursors:serde_json::from_str(&cj).unwrap_or_default(),updated_at:ua}) }
    pub fn clear_checkpoint(&self,platform:&str,username:&str){ let key=format!("{}:{}",platform.to_lowercase(),username.to_lowercase()); let c=self.conn.lock().unwrap(); let _=c.execute("DELETE FROM checkpoints WHERE key=?",params![key]); }
    pub fn is_untracked(&self,platform:&str,username:&str)->bool{ let c=self.conn.lock().unwrap(); c.query_row("SELECT 1 FROM untracked_profiles WHERE platform=? COLLATE NOCASE AND username=? COLLATE NOCASE",params![platform,username],|_|Ok(())).optional().unwrap_or(None).is_some() }
    pub fn track_profile(&self,profile:&TrackedProfileRecord){
        let np=profile.platform.to_lowercase(); let nu=profile.username.to_lowercase(); let c=self.conn.lock().unwrap();
        let _=c.execute("DELETE FROM untracked_profiles WHERE platform=? COLLATE NOCASE AND username=? COLLATE NOCASE",params![np,nu]);
        let _=c.execute("INSERT OR REPLACE INTO tracked_profiles (platform,username,profile_url,target_dir,choice,last_pulled_at,media_count,status) VALUES (?,?,?,?,?,?,?,?)",params![np,nu,profile.profile_url,profile.target_dir,profile.choice,profile.last_pulled_at,profile.media_count,profile.status]);
    }
    pub fn get_tracked_profiles(&self)->Vec<TrackedProfileRecord>{ self.sync_disk_profiles(None,false); self.get_tracked_profiles_no_sync() }
    pub fn get_tracked_profiles_no_sync(&self)->Vec<TrackedProfileRecord>{
        let c=self.conn.lock().unwrap(); let mut stmt=c.prepare("SELECT platform,username,profile_url,target_dir,choice,last_pulled_at,media_count,status FROM tracked_profiles ORDER BY last_pulled_at DESC").unwrap();
        let rows=stmt.query_map([],|r|Ok(TrackedProfileRecord{platform:r.get(0)?,username:r.get(1)?,profile_url:r.get(2)?,target_dir:r.get(3)?,choice:r.get(4)?,last_pulled_at:r.get(5)?,media_count:r.get::<_,i64>(6).unwrap_or(0),status:r.get(7)?})).unwrap();
        rows.flatten().collect()
    }
    pub fn get_tracked_profile(&self,platform:&str,username:&str)->Option<TrackedProfileRecord>{
        let c=self.conn.lock().unwrap(); c.query_row("SELECT platform,username,profile_url,target_dir,choice,last_pulled_at,media_count,status FROM tracked_profiles WHERE platform=? COLLATE NOCASE AND username=? COLLATE NOCASE",params![platform,username],|r|Ok(TrackedProfileRecord{platform:r.get(0)?,username:r.get(1)?,profile_url:r.get(2)?,target_dir:r.get(3)?,choice:r.get(4)?,last_pulled_at:r.get(5)?,media_count:r.get::<_,i64>(6).unwrap_or(0),status:r.get(7)?})).optional().ok().flatten()
    }
    pub fn untrack_profile(&self,platform:&str,username:&str){ let np=platform.to_lowercase(); let nu=username.to_lowercase(); let c=self.conn.lock().unwrap(); let _=c.execute("DELETE FROM tracked_profiles WHERE platform=? COLLATE NOCASE AND username=? COLLATE NOCASE",params![platform,username]); let _=c.execute("INSERT OR REPLACE INTO untracked_profiles (platform,username,untracked_at) VALUES (?,?,?)",params![np,nu,now_iso()]); }
    pub fn clear_tracked_profiles(&self){ let now=now_iso(); let c=self.conn.lock().unwrap(); let _=c.execute_batch(&format!("INSERT OR REPLACE INTO untracked_profiles (platform,username,untracked_at) SELECT platform,username,'{}' FROM tracked_profiles; DELETE FROM tracked_profiles;",now)); }
    pub fn sync_disk_profiles(&self,custom_base:Option<&str>,force:bool)->(usize,usize,usize){
        if self.resolved_path.to_string_lossy()==":memory:" && !force {return (0,0,0);}
        let now_ms=SystemTime::now().duration_since(UNIX_EPOCH).map(|d|d.as_millis() as u64).unwrap_or(0);
        { let mut last=self.last_disk_sync_ms.lock().unwrap(); if !force && now_ms.saturating_sub(*last)<30000{return (0,0,0);} *last=now_ms; }
        if !force{
            let fp=dir_fingerprint(&resolve_download_base_dir(custom_base));
            let stored={ let c=self.conn.lock().unwrap(); c.query_row("SELECT value FROM disk_sync_meta WHERE key='fingerprint'",[],|r|r.get::<_,String>(0)).optional().ok().flatten() };
            if stored.as_deref()==Some(fp.as_str()){ return (0,0,0); }
            let res=sync_disk_profiles_to_ledger(self,custom_base);
            let fp2=dir_fingerprint(&resolve_download_base_dir(custom_base));
            { let c=self.conn.lock().unwrap(); let _=c.execute("INSERT OR REPLACE INTO disk_sync_meta (key,value) VALUES ('fingerprint',?)",params![fp2]); }
            return res;
        }
        sync_disk_profiles_to_ledger(self,custom_base)
    }
}

pub fn dir_fingerprint(base:&Path)->String{
    fn walk(cur:&Path,depth:usize,out:&mut Vec<String>){
        let md=std::fs::metadata(cur).ok();
        let mt=md.and_then(|m|m.modified().ok()).and_then(|tms|tms.duration_since(UNIX_EPOCH).ok()).map(|d|d.as_millis()).unwrap_or(0);
        out.push(format!("{}@{}",cur.to_string_lossy(),mt));
        if depth>=3{return;}
        let rd=match std::fs::read_dir(cur){Ok(r)=>r,Err(_)=>return};
        let mut entries:Vec<_>=rd.flatten().collect();
        entries.sort_by_key(|e|e.file_name());
        for e in entries{
            let p=e.path();
            if p.is_dir(){ walk(&p,depth+1,out); }
        }
    }
    if !base.exists(){ return "missing".to_string(); }
    let mut parts:Vec<String>=Vec::new();
    walk(base,0,&mut parts);
    let mut h:u64=1469598103934665603;
    for part in &parts{ for b in part.bytes(){ h^=b as u64; h=h.wrapping_mul(1099511628211); } }
    format!("{}:{}",parts.len(),h)
}
pub const IMAGE_EXTS:[&str;6]=["jpg","jpeg","png","webp","heic","gif"];
pub const VIDEO_EXTS:[&str;7]=["mp4","mov","mkv","webm","avi","m4v","flv"];
pub const AUDIO_EXTS:[&str;4]=["mp3","m4a","wav","aac"];
pub fn is_media_file(name:&str)->bool{
    if name.starts_with('.'){return false;}
    if name.ends_with(".download")||name.ends_with(".tmp")||name.ends_with(".part"){return false;}
    let ext=name.rsplit('.').next().unwrap_or("").to_lowercase();
    IMAGE_EXTS.contains(&ext.as_str())||VIDEO_EXTS.contains(&ext.as_str())||AUDIO_EXTS.contains(&ext.as_str())
}
#[derive(Debug,Clone)] pub struct DiskMediaStats{ pub count:i64, pub last_mtime_ms:i64, pub choice:String, pub photo_count:i64, pub video_count:i64 }
pub fn count_media_files_in_dir(dir:&Path)->DiskMediaStats{
    fn walk(cur:&Path,photos:&mut i64,videos:&mut i64,last:&mut i64){
        let rd=match std::fs::read_dir(cur){Ok(r)=>r,Err(_)=>return};
        for e in rd.flatten(){ let name=e.file_name().to_string_lossy().to_string(); if name.starts_with('.'){continue;} let p=e.path();
            if p.is_dir(){ walk(&p,photos,videos,last); }
            else if is_media_file(&name){ let ext=name.rsplit('.').next().unwrap_or("").to_lowercase(); if IMAGE_EXTS.contains(&ext.as_str()){*photos+=1;} else {*videos+=1;} if let Ok(m)=std::fs::metadata(&p){ if let Ok(t)=m.modified(){ let ms=t.duration_since(UNIX_EPOCH).map(|d|d.as_millis() as i64).unwrap_or(0); if ms>*last{*last=ms;} } } }
        }
    }
    if !dir.exists(){ return DiskMediaStats{count:0,last_mtime_ms:0,choice:"all".into(),photo_count:0,video_count:0}; }
    let (mut ph,mut vi,mut last)=(0,0,0); walk(dir,&mut ph,&mut vi,&mut last);
    let choice=if ph>0&&vi==0{"photos"}else if vi>0&&ph==0{"videos"}else{"all"};
    DiskMediaStats{count:ph+vi,last_mtime_ms:last,choice:choice.into(),photo_count:ph,video_count:vi}
}
pub fn extract_archive_item_ids(dir:&Path)->Vec<String>{
    let mut ids:HashSet<String>=HashSet::new();
    let mut candidates=vec![dir.to_path_buf()];
    if let Ok(rd)=std::fs::read_dir(dir){ for e in rd.flatten(){ if e.path().is_dir() && !e.file_name().to_string_lossy().starts_with('.'){ candidates.push(e.path()); } } }
    for cdir in candidates{
        // json archive
        if let Ok(raw)=std::fs::read_to_string(cdir.join(".open-nami-archive.json")){ if let Ok(v)=serde_json::from_str::<serde_json::Value>(&raw){ if let Some(arr)=v.as_array(){ for it in arr{ if let Some(s)=it.as_str(){ids.insert(s.to_string());} else {ids.insert(it.to_string());} } } } }
        for fname in ["archive.txt","archive_yt-dlp.txt"]{
            if let Ok(raw)=std::fs::read_to_string(cdir.join(fname)){ for line in raw.lines(){ let l=line.trim(); if l.is_empty()||l.starts_with('#'){continue;} if let Some(last)=l.split_whitespace().last(){ids.insert(last.to_string());} } }
        }
        let gpath=cdir.join("archive_gallery-dl.sqlite3");
        if gpath.exists(){ if let Ok(conn)=Connection::open(&gpath){ if let Ok(mut stmt)=conn.prepare("SELECT entry FROM archive"){ let rows=stmt.query_map([],|r|Ok(r.get::<_,String>(0).unwrap_or_default())); if let Ok(rows)=rows{ for row in rows.flatten(){ let entry=row.trim().to_string(); if entry.is_empty(){continue;} ids.insert(entry.clone()); let low=entry.to_lowercase(); for pref in ["instagram","tiktok","twitter","facebook","x"]{ if low.starts_with(pref){ let stripped=&entry[pref.len()..]; ids.insert(stripped.to_string()); if let Some(dot)=stripped.rfind('.'){ let ext=&stripped[dot+1..]; if ext.len()>=2&&ext.len()<=5&&ext.chars().all(|c|c.is_ascii_alphanumeric()){ ids.insert(stripped[..dot].to_string()); } } break; } } } } } } }
    }
    ids.into_iter().collect()
}
pub fn sync_disk_profiles_to_ledger(ledger:&MediaLedger,custom_base:Option<&str>)->(usize,usize,usize){
    let base=resolve_download_base_dir(custom_base); if !base.exists(){return (0,0,0);}
    let known=["instagram","tiktok","facebook","x"];
    let (mut scanned,mut added,mut updated)=(0,0,0);
    let rd=match std::fs::read_dir(&base){Ok(r)=>r,Err(_)=>return (0,0,0)};
    for pe in rd.flatten(){ if !pe.path().is_dir(){continue;} let platform=pe.file_name().to_string_lossy().to_lowercase(); if !known.contains(&platform.as_str()){continue;}
        let rd2=match std::fs::read_dir(pe.path()){Ok(r)=>r,Err(_)=>continue};
        for ce in rd2.flatten(){ if !ce.path().is_dir(){continue;} let uname_raw=ce.file_name().to_string_lossy().to_string(); if uname_raw.starts_with('.'){continue;} let username=uname_raw.to_lowercase(); if ledger.is_untracked(&platform,&username){continue;}
            let stats=count_media_files_in_dir(&ce.path()); if stats.count==0{continue;} scanned+=1;
            let existing=ledger.get_tracked_profile(&platform,&username);
            let needs=!existing.as_ref().map(|e|e.media_count==stats.count&&e.target_dir==ce.path().to_string_lossy()).unwrap_or(false);
            if needs{
                let archive_ids=extract_archive_item_ids(&ce.path());
                if !archive_ids.is_empty(){ let mtime=chrono::DateTime::from_timestamp_millis(stats.last_mtime_ms).map(|d|d.to_rfc3339()).unwrap_or_else(now_iso); let records:Vec<MediaRecord>=archive_ids.iter().map(|id|MediaRecord{id:id.clone(),platform:platform.clone(),author:username.clone(),url:String::new(),filename:String::new(),file_path:String::new(),downloaded_at:mtime.clone()}).collect(); ledger.record_media_batch(&records); }
                match existing{ None=>{
                    let sp=match platform.as_str(){"instagram"=>SupportedPlatform::Instagram,"tiktok"=>SupportedPlatform::Tiktok,"facebook"=>SupportedPlatform::Facebook,_=>SupportedPlatform::X};
                    let profile_url=build_profile_url(sp,&username);
                    let last=if stats.last_mtime_ms>0{chrono::DateTime::from_timestamp_millis(stats.last_mtime_ms).map(|d|d.to_rfc3339()).unwrap_or_else(now_iso)}else{now_iso()};
                    ledger.track_profile(&TrackedProfileRecord{platform:platform.clone(),username:username.clone(),profile_url,target_dir:ce.path().to_string_lossy().to_string(),choice:stats.choice.clone(),last_pulled_at:last,media_count:stats.count,status:Some("ok".into())}); added+=1;
                } Some(mut ex)=>{ ex.target_dir=ce.path().to_string_lossy().to_string(); ex.media_count=stats.count; if ex.choice.is_empty(){ex.choice=stats.choice.clone();} ledger.track_profile(&ex); updated+=1; } }
            }
        }
    }
    (scanned,added,updated)
}
// file checkpoint
pub const CHECKPOINT_FILENAME:&str=".open-nami-checkpoint.json";
#[derive(Debug,Clone,Serialize,Deserialize)] pub struct ExtractorCheckpoint{ pub version:i64, pub platform:String, pub username:String, #[serde(rename="updatedAt")] pub updated_at:String, pub cursors:HashMap<String,String>, pub completed:bool }
pub fn load_file_checkpoint(dest:&Path)->Option<ExtractorCheckpoint>{ let raw=std::fs::read_to_string(dest.join(CHECKPOINT_FILENAME)).ok()?; serde_json::from_str(&raw).ok() }
pub fn save_file_checkpoint(dest:&Path,cp:&ExtractorCheckpoint){ let _=std::fs::create_dir_all(dest); let tmp=dest.join(format!("{}.tmp",CHECKPOINT_FILENAME)); if let Ok(s)=serde_json::to_string_pretty(cp){ let _=std::fs::write(&tmp,s); let _=std::fs::rename(&tmp,dest.join(CHECKPOINT_FILENAME)); } }
pub fn clear_file_checkpoint(dest:&Path){ let _=std::fs::remove_file(dest.join(CHECKPOINT_FILENAME)); }
#[cfg(test)] mod tests{ use super::*; #[test] fn ledger_roundtrip(){ let l=MediaLedger::in_memory(); l.track_profile(&TrackedProfileRecord{platform:"Instagram".into(),username:"NatGeo".into(),profile_url:"https://www.instagram.com/natgeo/".into(),target_dir:"/tmp/x".into(),choice:"all".into(),last_pulled_at:now_iso(),media_count:3,status:Some("ok".into())}); assert_eq!(l.get_tracked_profiles_no_sync().len(),1); assert!(l.get_tracked_profile("instagram","natgeo").is_some()); l.record_media(&MediaRecord{id:"abc".into(),platform:"instagram".into(),author:"natgeo".into(),url:String::new(),filename:"abc.jpg".into(),file_path:"/tmp/abc.jpg".into(),downloaded_at:now_iso()}); assert!(l.has_media("abc",Some("instagram"),Some("natgeo"))); l.untrack_profile("instagram","natgeo"); assert!(l.is_untracked("instagram","NATGEO")); } }