use crate::config::load_config;
use crate::cookies::{create_browser_cookie_copy, create_safe_cookie_copy, find_cookie_file, resolve_browser_cookie_arg};
use crate::downloader::{download_media_items, DownloadOptions, ProgressEvent};
use crate::extractors::{get_extractor, SubDir};
use crate::filters::{parse_date_boundary_opt, parse_limit_num};
use crate::ledger::{count_media_files_in_dir, extract_archive_item_ids, load_file_checkpoint, save_file_checkpoint, clear_file_checkpoint, ExtractorCheckpoint, MediaLedger, MediaRecord, TrackedProfileRecord};
use crate::parser::{ParsedProfile, Platform};
use crate::paths::{get_bin_dir, resolve_default_download_dir};
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[derive(Debug,Clone,Copy,PartialEq,Eq)] pub enum MediaTarget{ Photos, Videos, Stories, Highlights, All }
impl MediaTarget{ pub fn as_str(&self)->&'static str{match self{MediaTarget::Photos=>"photos",MediaTarget::Videos=>"videos",MediaTarget::Stories=>"stories",MediaTarget::Highlights=>"highlights",MediaTarget::All=>"all"}} pub fn from_str(s:&str)->Option<Self>{match s{"photos"=>Some(MediaTarget::Photos),"videos"=>Some(MediaTarget::Videos),"stories"=>Some(MediaTarget::Stories),"highlights"=>Some(MediaTarget::Highlights),"all"=>Some(MediaTarget::All),_=>None}} pub fn subdir_name(&self)->&'static str{match self{MediaTarget::Photos=>"Photos",MediaTarget::Videos=>"Videos",MediaTarget::Stories=>"Stories",MediaTarget::Highlights=>"Highlights",MediaTarget::All=>"All"}} }
#[derive(Debug,Clone)] pub struct EngineResult{ pub success:bool, pub downloaded_count:usize, pub skipped_count:usize, pub errors:Vec<String>, pub output_dir:PathBuf }
#[derive(Debug,Clone)] pub struct RunnerResult{ pub success:bool, pub downloaded:usize, pub skipped:usize, pub error:Option<String> }
pub const REFERER_MAP:[(Platform,&str);4]=[(Platform::Tiktok,"https://www.tiktok.com/"),(Platform::Instagram,"https://www.instagram.com/"),(Platform::X,"https://x.com/"),(Platform::Facebook,"https://www.facebook.com/")];

// ---------- exec / fetcher ----------
pub fn find_executable(name:&str)->Option<PathBuf>{
    let path_env=std::env::var("PATH").unwrap_or_default();
    let delim=if cfg!(windows){';'}else{':'};
    for dir in path_env.split(delim){ if dir.is_empty(){continue;}
        #[cfg(windows)] let exts=[".exe",".cmd",".bat",""];
        #[cfg(not(windows))] let exts=[""];
        for ext in exts{ let p=Path::new(dir).join(format!("{}{}",name,ext)); if p.is_file(){return Some(p);} }
    }
    None
}
pub fn resolve_engine_command(engine:&str)->(String,Vec<String>){
    let override_env=if engine=="gallery-dl"{std::env::var("GALLERY_DL_PATH").or_else(|_|std::env::var("GALLERY_DL_BINARY")).ok()}else{std::env::var("YT_DLP_PATH").or_else(|_|std::env::var("YT_DLP_BINARY")).ok()};
    if let Some(o)=override_env{ if !o.trim().is_empty(){return (o.trim().to_string(),vec![]);} }
    let bin_name=if cfg!(windows){format!("{}.exe",engine)}else{engine.to_string()};
    let local=get_bin_dir().join(&bin_name);
    if local.is_file(){return (local.to_string_lossy().to_string(),vec![]);}
    if let Some(p)=find_executable(engine){return (p.to_string_lossy().to_string(),vec![]);}
    (local.to_string_lossy().to_string(),vec![])
}
pub fn build_resolved_engine_command(_engine:&str,ensured:&str)->(String,Vec<String>){
    (ensured.trim().to_string(),vec![])
}
pub fn command_works(cmd:&str,args:&[&str])->bool{
    match Command::new(cmd).args(args).stdout(Stdio::null()).stderr(Stdio::null()).status(){ Ok(s)=>s.success(), Err(_)=>false }
}
pub fn get_binary_version(path:&str)->Option<String>{
    let out=Command::new(path).arg("--version").output().ok()?;
    if out.status.success(){ let s=String::from_utf8_lossy(&out.stdout).trim().to_string(); if !s.is_empty(){return Some(s);} }
    None
}
pub const UA:&str="Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
pub const YTDLP_RELEASE_BASE:&str="https://github.com/yt-dlp/yt-dlp/releases/latest/download";
pub const GALLERYDL_CODEBERG_API:&str="https://codeberg.org/api/v1/repos/mikf/gallery-dl/releases/latest";
pub const GALLERYDL_GITHUB_FALLBACK:&str="https://github.com/mikf/gallery-dl/releases/latest/download";
pub fn yt_dlp_asset_name()->&'static str{
    #[cfg(windows)]{return "yt-dlp.exe";}
    #[cfg(target_os="macos")]{return "yt-dlp_macos";}
    #[cfg(all(target_os="linux",target_arch="aarch64"))]{return "yt-dlp_linux_aarch64";}
    #[cfg(all(target_os="linux",not(target_arch="aarch64")))]{return "yt-dlp_linux";}
    #[cfg(not(any(windows,target_os="macos",target_os="linux")))]{return "yt-dlp_linux";}
}
pub fn gallery_dl_asset_name()->&'static str{ if cfg!(windows){"gallery-dl.exe"}else{"gallery-dl.bin"} }
pub fn download_binary(url:&str,target:&Path)->Result<PathBuf,String>{
    if let Some(p)=target.parent(){let _=std::fs::create_dir_all(p);}
    let client=reqwest::blocking::Client::builder().timeout(std::time::Duration::from_secs(120)).build().map_err(|e|e.to_string())?;
    let resp=client.get(url).header("User-Agent","open-nami").send().map_err(|e|e.to_string())?;
    if !resp.status().is_success(){ return Err(format!("Failed to download binary from {} (HTTP {}). Check your connection and try again.",url,resp.status().as_u16())); }
    let bytes=resp.bytes().map_err(|e|e.to_string())?;
    if bytes.len()<100*1024{ return Err(format!("Downloaded binary from {} is unexpectedly small ({} bytes). File may be incomplete or corrupted.",url,bytes.len())); }
    let tmp=PathBuf::from(format!("{}.download",target.to_string_lossy()));
    std::fs::write(&tmp,&bytes).map_err(|e|e.to_string())?;
    #[cfg(unix)]{ use std::os::unix::fs::PermissionsExt; let _=std::fs::set_permissions(&tmp,std::fs::Permissions::from_mode(0o755)); }
    std::fs::rename(&tmp,target).map_err(|e|e.to_string())?;
    Ok(target.to_path_buf())
}
pub fn download_latest_yt_dlp(on_status:&mut dyn FnMut(&str))->Result<PathBuf,String>{
    let dir=get_bin_dir(); let bin_name=if cfg!(windows){"yt-dlp.exe"}else{"yt-dlp"};
    let local=dir.join(bin_name); let asset=yt_dlp_asset_name();
    on_status(&format!("fetching latest yt-dlp ({})…",asset));
    download_binary(&format!("{}/{}",YTDLP_RELEASE_BASE,asset),&local)
}
pub fn gallery_dl_download_urls(asset:&str)->Vec<String>{
    let mut urls=Vec::new();
    let client=reqwest::blocking::Client::builder().timeout(std::time::Duration::from_secs(30)).build();
    if let Ok(client)=client{
        if let Ok(resp)=client.get(GALLERYDL_CODEBERG_API).header("User-Agent","open-nami").send(){
            if resp.status().is_success(){
                if let Ok(data)=resp.json::<serde_json::Value>(){
                    let mut found=None;
                    if let Some(assets)=data.get("assets").and_then(|v|v.as_array()){ for a in assets{ if a.get("name").and_then(|v|v.as_str())==Some(asset){ found=a.get("browser_download_url").or_else(||a.get("download_url")).and_then(|v|v.as_str()).map(|s|s.to_string()); break; } } }
                    if let Some(u)=found{urls.push(u);}
                    else if let Some(tag)=data.get("tag_name").and_then(|v|v.as_str()){ urls.push(format!("https://codeberg.org/mikf/gallery-dl/releases/download/{}/{}",tag,asset)); }
                }
            }
        }
    }
    urls.push(format!("{}/{}",GALLERYDL_GITHUB_FALLBACK,asset));
    urls
}
pub fn download_latest_gallery_dl(on_status:&mut dyn FnMut(&str))->Result<PathBuf,String>{
    #[cfg(target_os="macos")] return Err("Standalone gallery-dl binary is not distributed for macOS. Please install it via Homebrew: 'brew install gallery-dl'".into());
    #[cfg(not(target_os="macos"))]
    {
        let dir=get_bin_dir(); let bin_name=if cfg!(windows){"gallery-dl.exe"}else{"gallery-dl"};
        let local=dir.join(bin_name); let asset=gallery_dl_asset_name();
        let mut urls=gallery_dl_download_urls(asset);
        urls.dedup();
        let mut last_err=String::new();
        for url in &urls{ for _attempt in 0..2{ on_status("fetching gallery-dl from Codeberg / GitHub…"); match download_binary(url,&local){Ok(p)=>return Ok(p),Err(e)=>last_err=e} } }
        Err(format!("Could not download gallery-dl ({}). Check your connection and try again.",last_err))
    }
}
pub fn ensure_engine(engine:&str,on_status:&mut dyn FnMut(&str))->Result<String,String>{
    let bin_name=if cfg!(windows){format!("{}.exe",engine)}else{engine.to_string()};
    let override_env=if engine=="gallery-dl"{std::env::var("GALLERY_DL_PATH").or_else(|_|std::env::var("GALLERY_DL_BINARY")).ok()}else{std::env::var("YT_DLP_PATH").or_else(|_|std::env::var("YT_DLP_BINARY")).ok()};
    if let Some(o)=override_env{ if command_works(o.trim(),&["--version"]){return Ok(o.trim().to_string());} }
    let local=get_bin_dir().join(&bin_name);
    if command_works(local.to_string_lossy().as_ref(),&["--version"]){return Ok(local.to_string_lossy().to_string());}
    if command_works(engine,&["--version"]){return Ok(engine.to_string());}
    on_status(&format!("downloading bundled {} engine…",engine));
    let path=if engine=="yt-dlp"{download_latest_yt_dlp(on_status)?}else{download_latest_gallery_dl(on_status)?};
    Ok(path.to_string_lossy().to_string())
}
pub struct EngineUpdateResult{ pub engine:String, pub previous_version:Option<String>, pub current_version:String, pub updated:bool }
pub fn update_yt_dlp(on_status:&mut dyn FnMut(&str))->Result<EngineUpdateResult,String>{
    let local=get_bin_dir().join(if cfg!(windows){"yt-dlp.exe"}else{"yt-dlp"});
    let prev=if command_works(local.to_string_lossy().as_ref(),&["--version"]){get_binary_version(local.to_string_lossy().as_ref())}else if command_works("yt-dlp",&["--version"]){get_binary_version("yt-dlp")}else{None};
    on_status("fetching fresh standalone yt-dlp release…");
    let downloaded=download_latest_yt_dlp(on_status)?;
    let cur=get_binary_version(downloaded.to_string_lossy().as_ref()).unwrap_or_else(||"unknown".into());
    Ok(EngineUpdateResult{engine:"yt-dlp".into(),previous_version:prev.clone(),current_version:cur.clone(),updated:prev.as_deref()!=Some(&cur)})
}
pub fn update_gallery_dl(on_status:&mut dyn FnMut(&str))->Result<EngineUpdateResult,String>{
    let local=get_bin_dir().join(if cfg!(windows){"gallery-dl.exe"}else{"gallery-dl"});
    let prev=if command_works(local.to_string_lossy().as_ref(),&["--version"]){get_binary_version(local.to_string_lossy().as_ref())}else if command_works("gallery-dl",&["--version"]){get_binary_version("gallery-dl")}else{None};
    on_status("fetching fresh standalone gallery-dl release…");
    let downloaded=download_latest_gallery_dl(on_status)?;
    let cur=get_binary_version(downloaded.to_string_lossy().as_ref()).unwrap_or_else(||"unknown".into());
    Ok(EngineUpdateResult{engine:"gallery-dl".into(),previous_version:prev.clone(),current_version:cur.clone(),updated:prev.as_deref()!=Some(&cur)})
}

// ---------- gallery-dl ----------
pub const GDL_ARCHIVE:&str="archive_gallery-dl.sqlite3";
const PHOTO_FILTER:&str="extension in ('jpg','jpeg','png','gif','webp','bmp','jfif','heic','avif','tiff','svg')";
const VIDEO_FILTER:&str="extension in ('mp4','mov','webm','mkv','avi','flv','m4v')";
pub fn platform_sleep(platform:Platform)->&'static str{ match platform{Platform::Tiktok=>"0.6-1.2",Platform::Instagram=>"1.0-1.8",Platform::Facebook=>"1.0-1.8",_=>"0.8-1.5"} }
pub fn build_gallery_dl_args(dest_dir:&Path,sub_dir:&str,profile:&ParsedProfile,cookie_path:Option<&Path>,cookies_from_browser:Option<&str>,write_metadata:bool,limit:Option<u64>,since:Option<i64>,until:Option<i64>,abort_after_duplicates:Option<u32>)->Vec<String>{
    let mut args:Vec<String>=vec!["-D".into(),dest_dir.to_string_lossy().to_string(),"-o".into(),format!("user-agent={}",UA),"-o".into(),"cookies-update=false".into(),"-o".into(),"headers.sec-ch-ua=\"Google Chrome\";v=\"131\", \"Chromium\";v=\"131\", \"Not_A Brand\";v=\"24\"".into(),"-o".into(),"headers.sec-ch-ua-mobile=?0".into(),"-o".into(),"headers.sec-ch-ua-platform=\"Windows\"".into(),"--download-archive".into(),dest_dir.join(GDL_ARCHIVE).to_string_lossy().to_string(),"--retries".into(),"3".into(),"--sleep-429".into(),"10".into()];
    if let Some(a)=abort_after_duplicates{ if a>0{args.push("--abort".into());args.push(a.to_string());} }
    if let Some(s)=since{args.push("--date-after".into());args.push(s.to_string());}
    if let Some(u)=until{args.push("--date-before".into());args.push(u.to_string());}
    if let Some(l)=limit{ if l>0{args.push("--range".into());args.push(format!("1-{}",l));} }
    if write_metadata{args.push("--write-metadata".into());}
    let mut target_url=profile.clean_url.clone();
    let sleep_delay=platform_sleep(profile.platform);
    match sub_dir{
        "Photos"=>{ args.push("--filter".into());args.push(PHOTO_FILTER.into()); if profile.platform==Platform::Tiktok{args.push("-o".into());args.push("videos=false".into());args.push("-o".into());args.push("audio=false".into());} else if profile.platform==Platform::Instagram{args.push("-o".into());args.push("videos=false".into());} args.push("--sleep-request".into());args.push(sleep_delay.into()); }
        "Videos"=>{ args.push("--filter".into());args.push(VIDEO_FILTER.into()); if profile.platform==Platform::Tiktok{args.push("-o".into());args.push("photos=false".into());args.push("-o".into());args.push("avatar=false".into());args.push("-o".into());args.push("format=best".into());} args.push("--sleep-request".into());args.push(sleep_delay.into()); }
        "All"=>{ if profile.platform==Platform::Tiktok{args.push("-o".into());args.push("avatar=true".into());args.push("-o".into());args.push("format=best".into());} args.push("--sleep-request".into());args.push(sleep_delay.into()); }
        "Stories"=>{ if profile.platform==Platform::Instagram{ target_url=format!("https://www.instagram.com/stories/{}/",crate::http::url_encode(&profile.username)); args.push("--sleep-request".into());args.push("1.0-1.8".into()); } }
        "Highlights"=>{ if profile.platform==Platform::Instagram{ target_url=format!("https://www.instagram.com/{}/highlights/",crate::http::url_encode(&profile.username)); args.push("--sleep-request".into());args.push("1.0-1.8".into()); } }
        _=>{}
    }
    if let Some(c)=cookie_path{args.push("--cookies".into());args.push(c.to_string_lossy().to_string());}
    if let Some(b)=cookies_from_browser{ if b!="none"{args.push("--cookies-from-browser".into());args.push(b.into());} }
    args.push("--".into()); args.push(target_url);
    args
}
fn spawn_output_lines(child:&mut Child, on_line:&mut dyn FnMut(&str, bool))->(i32,String){
    // read stdout+stderr via threads into channel
    let (tx,rx)=std::sync::mpsc::channel::<(bool,String)>();
    let mut handles=vec![];
    if let Some(out)=child.stdout.take(){ let tx2=tx.clone(); handles.push(std::thread::spawn(move||{ let reader=BufReader::new(out); for line in reader.lines().flatten(){ let _=tx2.send((false,line)); } })); }
    if let Some(err)=child.stderr.take(){ let tx2=tx.clone(); handles.push(std::thread::spawn(move||{ let reader=BufReader::new(err); for line in reader.lines().flatten(){ let _=tx2.send((true,line)); } })); }
    drop(tx);
    let mut err_text=String::new();
    for (is_err,line) in rx{ if is_err{ err_text.push_str(&line); err_text.push('\n'); } on_line(&line,is_err); }
    for h in handles{ let _=h.join(); }
    let code=child.wait().map(|s|s.code().unwrap_or(-1)).unwrap_or(-1);
    (code,err_text)
}
pub fn run_gallery_dl(profile:&ParsedProfile,target_dir:&Path,sub_dir:&str,cookie_path:Option<&Path>,cookies_from_browser:Option<&str>,write_metadata:bool,limit:Option<u64>,since:Option<i64>,until:Option<i64>,abort_after:Option<u32>,cancelled:&Arc<AtomicBool>,on_progress:&mut dyn FnMut(ProgressEvent))->RunnerResult{
    if limit==Some(0){return RunnerResult{success:true,downloaded:0,skipped:0,error:None};}
    let dest_dir=if sub_dir=="All"{target_dir.to_path_buf()}else{target_dir.join(sub_dir)};
    let _=std::fs::create_dir_all(&dest_dir);
    let args=build_gallery_dl_args(&dest_dir,sub_dir,profile,cookie_path,cookies_from_browser,write_metadata,limit,since,until,abort_after);
    let ensured=match ensure_engine("gallery-dl",&mut |status|{ on_progress(ProgressEvent{job:sub_dir.into(),downloaded:0,skipped:0,current_file:None,file_path:None,status_text:status.into(),item_id:None}); }){Ok(c)=>c,Err(e)=>return RunnerResult{success:false,downloaded:0,skipped:0,error:Some(e)}};
    let (cmd,base)=build_resolved_engine_command("gallery-dl",&ensured);
    let mut full=base; full.extend(args);
    on_progress(ProgressEvent{job:sub_dir.into(),downloaded:0,skipped:0,current_file:None,file_path:None,status_text:"downloading with gallery-dl…".into(),item_id:None});
    let mut child=match Command::new(&cmd).args(&full).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn(){Ok(c)=>c,Err(e)=>return RunnerResult{success:false,downloaded:0,skipped:0,error:Some(e.to_string())}};
    let mut downloaded=0usize; let mut skipped=0usize; let mut err_out=String::new();
    let dest_c=dest_dir.clone();
    let (code,mut stderr_text)=spawn_output_lines(&mut child,&mut |line,is_err|{
        if cancelled.load(Ordering::Relaxed){ /* continue draining */ }
        let t=line.trim(); if t.is_empty(){return;}
        if is_err{ err_out.push_str(line); err_out.push('\n'); if line.contains("429 Too Many Requests")||line.contains("Waiting for"){ on_progress(ProgressEvent{job:sub_dir.into(),downloaded,skipped,current_file:None,file_path:None,status_text:"rate-limited by platform, waiting…".into(),item_id:None}); } return; }
        if t.starts_with('#'){ skipped+=1; let fname=Path::new(t[1..].trim()).file_name().map(|s|s.to_string_lossy().to_string()).unwrap_or_default(); on_progress(ProgressEvent{job:sub_dir.into(),downloaded,skipped,current_file:Some(fname.clone()),file_path:None,status_text:format!("Skipped: {}",fname),item_id:None}); }
        else if t.ends_with(".jpg")||t.ends_with(".jpeg")||t.ends_with(".png")||t.ends_with(".mp4")||t.ends_with(".webp")||t.contains('/')||t.contains('\\'){ downloaded+=1; let resolved=if Path::new(t).is_absolute(){PathBuf::from(t)}else{dest_c.join(t)}; let fname=resolved.file_name().map(|s|s.to_string_lossy().to_string()).unwrap_or_default(); on_progress(ProgressEvent{job:sub_dir.into(),downloaded,skipped,current_file:Some(fname.clone()),file_path:Some(resolved),status_text:format!("Saved: {}",fname),item_id:None}); }
    });
    if stderr_text.is_empty(){stderr_text=err_out;}
    RunnerResult{success:code==0,downloaded,skipped,error:if code!=0{Some(stderr_text.chars().rev().take(300).collect::<String>().chars().rev().collect())}else{None}}
}
// ---------- yt-dlp ----------
pub const YTDLP_ARCHIVE:&str="archive_yt-dlp.txt";
pub fn format_yt_date(epoch:i64)->String{ chrono::DateTime::from_timestamp(epoch,0).map(|d|d.format("%Y%m%d").to_string()).unwrap_or_default() }
pub fn build_yt_dlp_args(dest_dir:&Path,platform:Platform,clean_url:&str,cookie_path:Option<&Path>,cookies_from_browser:Option<&str>,write_metadata:bool,limit:Option<u64>,since:Option<i64>,until:Option<i64>)->Vec<String>{
    let mut args:Vec<String>=vec!["-o".into(),dest_dir.join("%(title).150B [%(id)s].%(ext)s").to_string_lossy().to_string(),"--windows-filenames".into(),"--newline".into(),"--ignore-errors".into(),"--no-overwrites".into(),"--user-agent".into(),UA.into(),"--download-archive".into(),dest_dir.join(YTDLP_ARCHIVE).to_string_lossy().to_string(),"--concurrent-fragments".into(),"4".into(),"--retries".into(),"3".into(),"--fragment-retries".into(),"5".into(),"--impersonate".into(),"chrome".into()];
    if let Some(s)=since{args.push("--dateafter".into());args.push(format_yt_date(s));}
    if let Some(u)=until{args.push("--datebefore".into());args.push(format_yt_date(u));}
    if let Some(l)=limit{ if l>0{args.push("--max-downloads".into());args.push(l.to_string());} }
    match platform{ Platform::Tiktok=>{args.push("--sleep-requests".into());args.push("0.5:1.2".into());args.push("--retry-sleep".into());args.push("429:exp=5:30".into());}, Platform::Instagram=>{args.push("--sleep-requests".into());args.push("1.0:2.0".into());args.push("--retry-sleep".into());args.push("429:exp=5:30".into());}, Platform::X=>{args.push("--sleep-requests".into());args.push("0.8:1.8".into());args.push("--retry-sleep".into());args.push("429:exp=5:30".into());}, _=>{} }
    if write_metadata{args.push("--write-info-json".into());args.push("--write-description".into());}
    if let Some(c)=cookie_path{args.push("--cookies".into());args.push(c.to_string_lossy().to_string());}
    if let Some(b)=cookies_from_browser{ if b!="none"{args.push("--cookies-from-browser".into());args.push(b.into());} }
    args.push("--".into()); args.push(clean_url.to_string());
    args
}
pub fn run_yt_dlp(profile:&ParsedProfile,target_dir:&Path,cookie_path:Option<&Path>,cookies_from_browser:Option<&str>,write_metadata:bool,limit:Option<u64>,since:Option<i64>,until:Option<i64>,_abort_after:Option<u32>,_cancelled:&Arc<AtomicBool>,on_progress:&mut dyn FnMut(ProgressEvent))->RunnerResult{
    if limit==Some(0){return RunnerResult{success:true,downloaded:0,skipped:0,error:None};}
    let dest_dir=target_dir.join("Videos"); let _=std::fs::create_dir_all(&dest_dir);
    let args=build_yt_dlp_args(&dest_dir,profile.platform,&profile.clean_url,cookie_path,cookies_from_browser,write_metadata,limit,since,until);
    let ensured=match ensure_engine("yt-dlp",&mut |status|{ on_progress(ProgressEvent{job:"Videos".into(),downloaded:0,skipped:0,current_file:None,file_path:None,status_text:status.into(),item_id:None}); }){Ok(c)=>c,Err(e)=>return RunnerResult{success:false,downloaded:0,skipped:0,error:Some(e)}};
    let (cmd,base)=build_resolved_engine_command("yt-dlp",&ensured);
    let mut full=base; full.extend(args);
    on_progress(ProgressEvent{job:"Videos".into(),downloaded:0,skipped:0,current_file:None,file_path:None,status_text:"downloading with yt-dlp…".into(),item_id:None});
    let mut child=match Command::new(&cmd).args(&full).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn(){Ok(c)=>c,Err(e)=>return RunnerResult{success:false,downloaded:0,skipped:0,error:Some(e.to_string())}};
    let mut downloaded=0usize; let mut skipped=0usize; let mut err_out=String::new();
    let mut curr_path:Option<PathBuf>=None; let mut curr_file:Option<String>=None;
    let dest_c=dest_dir.clone();
    let (code,stderr_text)=spawn_output_lines(&mut child,&mut |line,_is_err|{
        let t=line.trim(); if t.is_empty(){return;}
        if t.contains("has already been recorded in the archive")||(t.contains("[download] Destination:")&&t.contains("already exists")){ skipped+=1; on_progress(ProgressEvent{job:"Videos".into(),downloaded,skipped,current_file:None,file_path:None,status_text:"Skipped: Already archived".into(),item_id:None}); }
        else if t.contains("[download] Destination:"){ let d=t.replace("[download] Destination:","").trim().to_string(); let p=if Path::new(&d).is_absolute(){PathBuf::from(&d)}else{dest_c.join(&d)}; curr_file=p.file_name().map(|s|s.to_string_lossy().to_string()); curr_path=Some(p.clone()); on_progress(ProgressEvent{job:"Videos".into(),downloaded,skipped,current_file:curr_file.clone(),file_path:Some(p),status_text:format!("Downloading: {}",curr_file.clone().unwrap_or_default()),item_id:None}); }
        else if t.starts_with("[Merger] Merging formats into \"")&&t.ends_with('"'){ let d=&t["[Merger] Merging formats into \"".len()..t.len()-1]; let p=if Path::new(d).is_absolute(){PathBuf::from(d)}else{dest_c.join(d)}; curr_file=p.file_name().map(|s|s.to_string_lossy().to_string()); curr_path=Some(p); }
        else if t.contains("100% of"){ downloaded+=1; let item_id=curr_file.as_ref().and_then(|f|regex::Regex::new(r"\[([^\]]+)\]\.[^.]+$").unwrap().captures(f)).and_then(|c|c.get(1)).map(|m|m.as_str().to_string()); on_progress(ProgressEvent{job:"Videos".into(),downloaded,skipped,current_file:curr_file.clone(),file_path:curr_path.clone(),status_text:if let Some(f)=&curr_file{format!("Saved: {}",f)}else{format!("Completed {} videos",downloaded)},item_id}); }
        else if t.starts_with("ERROR:"){ err_out.push_str(t); err_out.push('\n'); }
    });
    let ok=code==0||code==101||downloaded>0;
    let err_text=if err_out.is_empty(){stderr_text}else{err_out};
    RunnerResult{success:ok,downloaded,skipped,error:if !ok{Some(err_text.chars().rev().take(300).collect::<String>().chars().rev().collect())}else{None}}
}

// ---------- dispatcher ----------
pub struct DispatchOptions{
    pub profile:ParsedProfile, pub choice:MediaTarget, pub output_dir:Option<PathBuf>,
    pub since:Option<String>, pub until:Option<String>, pub since_ts:Option<i64>, pub until_ts:Option<i64>,
    pub limit:Option<u64>, pub resume:bool, pub write_metadata:bool, pub cookies_from_browser:Option<String>,
    pub no_track:bool, pub early_exit_threshold:Option<u32>, pub cancelled:Arc<AtomicBool>,
}
pub fn cleanup_empty_category_dirs(target:&Path){
    for dir_name in ["All","Stories","Highlights","Photos","Videos"]{
        let full=target.join(dir_name); if !full.exists(){continue;}
        let entries:Vec<String>=match std::fs::read_dir(&full){Ok(rd)=>rd.flatten().map(|e|e.file_name().to_string_lossy().to_string()).collect(),Err(_)=>continue};
        let archives=[".open-nami-archive.json","archive.txt","archive_yt-dlp.txt","archive_gallery-dl.sqlite3"];
        let non_archive:Vec<&String>=entries.iter().filter(|e|!archives.contains(&e.as_str())).collect();
        if non_archive.is_empty(){
            let mut has_ids=false;
            for e in &entries{
                if e==".open-nami-archive.json"{ if let Ok(raw)=std::fs::read_to_string(full.join(e)){ if let Ok(v)=serde_json::from_str::<serde_json::Value>(&raw){ if v.as_array().map(|a|!a.is_empty()).unwrap_or(false){has_ids=true;} } } }
                else if e=="archive.txt"||e=="archive_yt-dlp.txt"{ if let Ok(raw)=std::fs::read_to_string(full.join(e)){ if !raw.trim().is_empty(){has_ids=true;} } }
                else if e=="archive_gallery-dl.sqlite3"{ if !extract_archive_item_ids(&full).is_empty(){has_ids=true;} }
            }
            if !has_ids{ for e in &entries{ let _=std::fs::remove_file(full.join(e)); } let _=std::fs::remove_dir(&full); }
        }
    }
}
pub fn filter_items(items:Vec<crate::extractors::MediaItem>,since:Option<i64>,until:Option<i64>,limit:Option<u64>,threshold:Option<u32>,ledger:&MediaLedger,platform:&str,username:&str)->Vec<crate::extractors::MediaItem>{
    let mut out=Vec::new(); let mut count=0u64; let mut consec=0u32; let mut last_post:Option<String>=None;
    for item in items{
        if let Some(l)=limit{ if count>=l{break;} }
        let post_id=item.carousel_id.clone().unwrap_or_else(||item.id.clone());
        let is_dup=ledger.has_media(&item.id,Some(platform),Some(username));
        let mut early=false;
        if is_dup{ if last_post.as_deref()!=Some(&post_id){consec+=1;last_post=Some(post_id.clone());} if let Some(th)=threshold{ if consec>=th{early=true;} } } else {consec=0;last_post=Some(post_id.clone());}
        let (include,stop)={
            let mut inc=true; let mut st=false;
            if let Some(d)=item.date{ if let Some(u)=until{ if d>u{inc=false;} } if inc{ if let Some(s)=since{ if d<s{inc=false;st=true;} } } }
            (inc,st)
        };
        if include{ if !is_dup{count+=1;} out.push(item); if let Some(l)=limit{ if count>=l{break;} } }
        if stop||early{break;}
    }
    out
}
pub fn dispatch_download(opts:&DispatchOptions,ledger:&MediaLedger,on_progress:&mut dyn FnMut(ProgressEvent))->EngineResult{
    let profile=&opts.profile;
    let target_dir=opts.output_dir.clone().unwrap_or_else(||resolve_default_download_dir(profile.platform.as_str(),&profile.username,None));
    if opts.cancelled.load(Ordering::Relaxed){ return EngineResult{success:false,downloaded_count:0,skipped_count:0,errors:vec!["Download aborted".into()],output_dir:target_dir}; }
    let _=std::fs::create_dir_all(&target_dir);
    let cfg=load_config();
    let raw_pref=opts.cookies_from_browser.clone().unwrap_or_else(||cfg.cookies_from_browser.clone());
    let cookies_from_browser=resolve_browser_cookie_arg(Some(&raw_pref));
    // cookie copy
    let mut cookie_copy:Option<crate::cookies::ResolvedCookie>=None;
    if profile.platform!=Platform::Unknown{
        if let Some(master)=find_cookie_file(profile.platform,None){ cookie_copy=create_safe_cookie_copy(&master); }
        if cookie_copy.is_none()&&!raw_pref.eq_ignore_ascii_case("none"){ cookie_copy=create_browser_cookie_copy(profile.platform,&raw_pref); }
    }
    let cookie_path:Option<PathBuf>=cookie_copy.as_ref().map(|c|c.file_path.clone());
    let mut total_downloaded=0usize; let mut total_skipped=0usize; let mut errors:Vec<String>=Vec::new();
    // progress wrapper records ledger on Saved
    let mut handle_progress=|p:&ProgressEvent,onp:&mut dyn FnMut(ProgressEvent)|{
        if let Some(cf)=&p.current_file{
            if p.status_text.starts_with("Saved:")||p.status_text.starts_with("Downloaded:"){
                let resolved=p.file_path.clone().unwrap_or_else(||target_dir.join(cf));
                if let Some(iid)=&p.item_id{ ledger.record_media(&MediaRecord{id:iid.clone(),platform:profile.platform.as_str().into(),author:profile.username.clone(),url:profile.clean_url.clone(),filename:cf.clone(),file_path:resolved.to_string_lossy().to_string(),downloaded_at:crate::ledger::now_iso()}); }
                ledger.record_media(&MediaRecord{id:format!("{}:{}:{}",profile.platform.as_str().to_lowercase(),profile.username.to_lowercase(),cf),platform:profile.platform.as_str().into(),author:profile.username.clone(),url:profile.clean_url.clone(),filename:cf.clone(),file_path:resolved.to_string_lossy().to_string(),downloaded_at:crate::ledger::now_iso()});
            }
        }
        onp(p.clone());
    };
    let sync_archives=|ledger:&MediaLedger|{
        let ids=extract_archive_item_ids(&target_dir); if ids.is_empty(){return;}
        let now=crate::ledger::now_iso();
        let records:Vec<MediaRecord>=ids.iter().map(|id|MediaRecord{id:format!("{}:{}:{}",profile.platform.as_str().to_lowercase(),profile.username.to_lowercase(),id),platform:profile.platform.as_str().into(),author:profile.username.clone(),url:profile.clean_url.clone(),filename:String::new(),file_path:String::new(),downloaded_at:now.clone()}).collect();
        ledger.record_media_batch(&records);
    };
    let since_ts=opts.since_ts.or_else(||parse_date_boundary_opt(opts.since.as_deref(),"since"));
    let until_ts=opts.until_ts.or_else(||parse_date_boundary_opt(opts.until.as_deref(),"until"));
    let global_limit=parse_limit_num(opts.limit).or_else(||cfg.default_limit);
    let saved_checkpoint=if opts.resume{load_file_checkpoint(&target_dir)}else{None};
    let mut current_cursors:HashMap<String,String>=saved_checkpoint.as_ref().map(|c|c.cursors.clone()).unwrap_or_default();
    let referer=REFERER_MAP.iter().find(|(p,_)|*p==profile.platform).map(|(_,r)|r.to_string());
    // helper closures as inline code via functions below using mutable state: implement runners as macros-ish blocks in loop
    let jobs:Vec<&str>=match opts.choice{ MediaTarget::Photos=>vec!["Photos"], MediaTarget::Videos=>vec!["Videos"], MediaTarget::Stories=>vec!["Stories"], MediaTarget::Highlights=>vec!["Highlights"], MediaTarget::All=>{ let mut v=vec!["All"]; if profile.platform==Platform::Instagram{v.push("Stories");v.push("Highlights");} v } };
    for job_name in jobs{
        if opts.cancelled.load(Ordering::Relaxed){break;}
        if let Some(gl)=global_limit{ if total_downloaded as u64>=gl{break;} }
        let remaining=global_limit.map(|gl|gl-(total_downloaded as u64));
        if job_name=="All"{
            let res=run_native(opts,ledger,&target_dir,sub_dir_from_name("All"),cookie_path.as_deref(),referer.as_deref(),since_ts,until_ts,remaining,&mut current_cursors,&mut handle_progress,on_progress);
            if (!res.success||(res.downloaded==0&&res.skipped==0))&&!opts.cancelled.load(Ordering::Relaxed){
                if profile.platform==Platform::Tiktok{
                    on_progress(ProgressEvent{job:"All".into(),downloaded:total_downloaded,skipped:total_skipped,current_file:None,file_path:None,status_text:"switching to gallery-dl engine…".into(),item_id:None});
                    let g=run_gallery_dl(profile,&target_dir,"All",cookie_path.as_deref(),cookies_from_browser.as_deref(),opts.write_metadata,remaining,since_ts,until_ts,opts.early_exit_threshold,&opts.cancelled,&mut |p|handle_progress(&p,on_progress));
                    if g.downloaded>0||g.skipped>0{sync_archives(ledger);}
                    total_downloaded+=g.downloaded; total_skipped+=g.skipped;
                    if !g.success{errors.push(format!("[All] {}",g.error.unwrap_or_else(||"Execution failed".into())));}
                    else if g.downloaded==0&&g.skipped==0&&!res.success{errors.push(format!("[All] {}",res.error.unwrap_or_else(||"Execution failed".into())));}
                } else {
                    on_progress(ProgressEvent{job:"Photos".into(),downloaded:total_downloaded,skipped:total_skipped,current_file:None,file_path:None,status_text:"switching to gallery-dl engine for photos…".into(),item_id:None});
                    let g=run_gallery_dl(profile,&target_dir,"Photos",cookie_path.as_deref(),cookies_from_browser.as_deref(),opts.write_metadata,remaining,since_ts,until_ts,opts.early_exit_threshold,&opts.cancelled,&mut |p|handle_progress(&p,on_progress));
                    if g.downloaded>0||g.skipped>0{sync_archives(ledger);}
                    total_downloaded+=g.downloaded; total_skipped+=g.skipped;
                    if !g.success{errors.push(format!("[Photos] {}",g.error.unwrap_or_else(||"Execution failed".into())));}
                    if global_limit.is_none()||(total_downloaded as u64)<global_limit.unwrap(){
                        let rem2=global_limit.map(|gl|gl-(total_downloaded as u64));
                        on_progress(ProgressEvent{job:"Videos".into(),downloaded:total_downloaded,skipped:total_skipped,current_file:None,file_path:None,status_text:"switching to yt-dlp engine for videos…".into(),item_id:None});
                        let y=run_yt_dlp(profile,&target_dir,cookie_path.as_deref(),cookies_from_browser.as_deref(),opts.write_metadata,rem2,since_ts,until_ts,opts.early_exit_threshold,&opts.cancelled,&mut |p|handle_progress(&p,on_progress));
                        if y.downloaded>0||y.skipped>0{ sync_archives(ledger); total_downloaded+=y.downloaded; total_skipped+=y.skipped; if !y.success{errors.push(format!("[Videos] {}",y.error.unwrap_or_else(||"Execution failed".into())));} }
                        else if !opts.cancelled.load(Ordering::Relaxed){
                            on_progress(ProgressEvent{job:"Videos".into(),downloaded:total_downloaded,skipped:total_skipped,current_file:None,file_path:None,status_text:"switching to gallery-dl engine for videos…".into(),item_id:None});
                            let g2=run_gallery_dl(profile,&target_dir,"Videos",cookie_path.as_deref(),cookies_from_browser.as_deref(),opts.write_metadata,rem2,since_ts,until_ts,opts.early_exit_threshold,&opts.cancelled,&mut |p|handle_progress(&p,on_progress));
                            if g2.downloaded>0||g2.skipped>0{sync_archives(ledger);}
                            total_downloaded+=g2.downloaded; total_skipped+=g2.skipped;
                            if !g2.success{errors.push(format!("[Videos] {}",g2.error.unwrap_or_else(||"Execution failed".into())));}
                            else if g2.downloaded==0&&g2.skipped==0&&!y.success{ if let Some(e)=&y.error{errors.push(format!("[Videos] {}",e));} }
                        }
                    }
                }
            } else { total_downloaded+=res.downloaded; total_skipped+=res.skipped; if !res.success{errors.push(format!("[All] {}",res.error.unwrap_or_else(||"Execution failed".into())));} }
        } else if job_name=="Videos"{
            let res=run_native(opts,ledger,&target_dir,SubDir::Videos,cookie_path.as_deref(),referer.as_deref(),since_ts,until_ts,remaining,&mut current_cursors,&mut handle_progress,on_progress);
            if res.downloaded>0||res.skipped>0{ total_downloaded+=res.downloaded; total_skipped+=res.skipped; if !res.success{errors.push(format!("[Videos] {}",res.error.unwrap_or_else(||"Execution failed".into())));} }
            else if !opts.cancelled.load(Ordering::Relaxed){
                on_progress(ProgressEvent{job:"Videos".into(),downloaded:total_downloaded,skipped:total_skipped,current_file:None,file_path:None,status_text:"switching to yt-dlp engine…".into(),item_id:None});
                let y=run_yt_dlp(profile,&target_dir,cookie_path.as_deref(),cookies_from_browser.as_deref(),opts.write_metadata,remaining,since_ts,until_ts,opts.early_exit_threshold,&opts.cancelled,&mut |p|handle_progress(&p,on_progress));
                if y.downloaded>0||y.skipped>0{ if y.downloaded>0||y.skipped>0{sync_archives(ledger);} total_downloaded+=y.downloaded; total_skipped+=y.skipped; if !y.success{errors.push(format!("[Videos] {}",y.error.unwrap_or_else(||"Execution failed".into())));} }
                else if !opts.cancelled.load(Ordering::Relaxed){
                    on_progress(ProgressEvent{job:"Videos".into(),downloaded:total_downloaded,skipped:total_skipped,current_file:None,file_path:None,status_text:"switching to gallery-dl engine…".into(),item_id:None});
                    let g=run_gallery_dl(profile,&target_dir,"Videos",cookie_path.as_deref(),cookies_from_browser.as_deref(),opts.write_metadata,remaining,since_ts,until_ts,opts.early_exit_threshold,&opts.cancelled,&mut |p|handle_progress(&p,on_progress));
                    if g.downloaded>0||g.skipped>0{sync_archives(ledger);}
                    total_downloaded+=g.downloaded; total_skipped+=g.skipped;
                    if !g.success{errors.push(format!("[Videos] {}",g.error.unwrap_or_else(||"Execution failed".into())));}
                    else if g.downloaded==0&&g.skipped==0&&(!y.success||!res.success){ if let Some(e)=y.error.clone().or_else(||res.error.clone()){errors.push(format!("[Videos] {}",e));} }
                }
            }
        } else {
            // Photos/Stories/Highlights
            let sub=sub_dir_from_name(job_name);
            let mut res=run_native(opts,ledger,&target_dir,sub,cookie_path.as_deref(),referer.as_deref(),since_ts,until_ts,remaining,&mut current_cursors,&mut handle_progress,on_progress);
            let is_auth=res.error.as_ref().map(|e|e.contains("cookie")||e.contains("session")||e.contains("(^s)")).unwrap_or(false);
            let has_browser=cookies_from_browser.is_some();
            if (!is_auth||has_browser)&&(!res.success||(res.downloaded==0&&res.skipped==0))&&!opts.cancelled.load(Ordering::Relaxed){
                on_progress(ProgressEvent{job:job_name.into(),downloaded:total_downloaded,skipped:total_skipped,current_file:None,file_path:None,status_text:"switching to gallery-dl engine…".into(),item_id:None});
                let g=run_gallery_dl(profile,&target_dir,job_name,cookie_path.as_deref(),cookies_from_browser.as_deref(),opts.write_metadata,remaining,since_ts,until_ts,opts.early_exit_threshold,&opts.cancelled,&mut |p|handle_progress(&p,on_progress));
                if g.downloaded>0||g.skipped>0{sync_archives(ledger);}
                if g.downloaded>0||g.skipped>0||(g.success&&res.error.is_none()){res=g;}
            }
            total_downloaded+=res.downloaded; total_skipped+=res.skipped;
            if !res.success{errors.push(format!("[{}] {}",job_name,res.error.unwrap_or_else(||"Execution failed".into())));}
        }
    }
    cleanup_empty_category_dirs(&target_dir);
    if errors.is_empty()&&!opts.cancelled.load(Ordering::Relaxed){ clear_file_checkpoint(&target_dir); }
    let success=errors.is_empty()||total_downloaded>0;
    let result=EngineResult{success,downloaded_count:total_downloaded,skipped_count:total_skipped,errors:errors.clone(),output_dir:target_dir.clone()};
    if !opts.no_track&&(result.success||result.downloaded_count>0){
        let disk=count_media_files_in_dir(&target_dir);
        let existing=ledger.get_tracked_profile(profile.platform.as_str(),&profile.username);
        let final_count=if disk.count>0{disk.count}else{existing.as_ref().map(|e|e.media_count).unwrap_or(0)+(result.downloaded_count as i64)};
        let choice_str=if opts.choice==MediaTarget::All&&disk.count>0{disk.choice.clone()}else{opts.choice.as_str().to_string()};
        ledger.track_profile(&TrackedProfileRecord{platform:profile.platform.as_str().into(),username:profile.username.clone(),profile_url:if profile.clean_url.is_empty(){format!("https://{}.com/{}",profile.platform.as_str(),profile.username)}else{profile.clean_url.clone()},target_dir:target_dir.to_string_lossy().to_string(),choice:choice_str,last_pulled_at:crate::ledger::now_iso(),media_count:final_count,status:Some(if errors.is_empty(){"ok".into()}else{"partial".into()})});
    }
    if let Some(cc)=cookie_copy{cc.cleanup();}
    result
}
pub fn sub_dir_from_name(s:&str)->SubDir{ SubDir::from_name(s) }
fn run_native(opts:&DispatchOptions,ledger:&MediaLedger,target_dir:&Path,sub:SubDir,cookie_path:Option<&Path>,referer:Option<&str>,since:Option<i64>,until:Option<i64>,remaining:Option<u64>,current_cursors:&mut HashMap<String,String>,handle_progress:&mut dyn FnMut(&ProgressEvent,&mut dyn FnMut(ProgressEvent)),on_progress:&mut dyn FnMut(ProgressEvent))->RunnerResult{
    let profile=&opts.profile;
    if remaining==Some(0){return RunnerResult{success:true,downloaded:0,skipped:0,error:None};}
    let dest=if sub==SubDir::All{target_dir.to_path_buf()}else{target_dir.join(sub.name())};
    let key=if sub==SubDir::All{"timeline".to_string()}else{sub.name().to_lowercase()};
    let initial_cursor=if opts.resume{current_cursors.get(&key).cloned()}else{None};
    let Some(sp)=profile.platform.supported() else{return RunnerResult{success:false,downloaded:0,skipped:0,error:Some("unknown platform".into())}};
    let extractor=get_extractor(sp);
    let ext_opts=crate::extractors::ExtractOptions{sub_dir:sub,cookie_path:cookie_path.map(|p|p.to_path_buf()),since,until,limit:remaining,initial_cursor,early_exit_threshold:opts.early_exit_threshold};
    let prog_job=sub.name().to_string();
    let (items,cursors)=match extractor.extract(profile,&ext_opts,&mut |stage,found,msg|{
        // native progress mapped to engine progress status (found count encoded in status)
        let _=(stage,found,msg);
    }){ Ok(v)=>v, Err(e)=>return RunnerResult{success:false,downloaded:0,skipped:0,error:Some(e)} };
    // merge cursors + save checkpoint file
    for (k,v) in &cursors{ if v.is_empty(){current_cursors.remove(k);}else{current_cursors.insert(k.clone(),v.clone());} }
    save_file_checkpoint(target_dir,&ExtractorCheckpoint{version:1,platform:profile.platform.as_str().into(),username:profile.username.clone(),updated_at:crate::ledger::now_iso(),cursors:current_cursors.clone(),completed:current_cursors.is_empty()});
    let filtered=filter_items(items,since,until,remaining,opts.early_exit_threshold,ledger,profile.platform.as_str(),&profile.username);
    let mut dest_map=None;
    if sub==SubDir::All{ let mut m=HashMap::new(); m.insert("photo".into(),target_dir.join("Photos")); m.insert("video".into(),target_dir.join("Videos")); dest_map=Some(m); }
    let dl_opts=DownloadOptions{dest_dir:dest,dest_dir_map:dest_map,cookie_path:cookie_path.map(|p|p.to_path_buf()),referer:referer.map(|s|s.to_string()),limit:remaining,write_metadata:opts.write_metadata,default_platform:Some(profile.platform.as_str().into()),default_author:Some(profile.username.clone())};
    let res=download_media_items(filtered,&dl_opts,&format!("{} {}",profile.username,prog_job),&mut |p|{ handle_progress(&p,on_progress); });
    RunnerResult{success:res.errors.is_empty(),downloaded:res.downloaded,skipped:res.skipped,error:if res.errors.is_empty(){None}else{Some(res.errors.join("; "))}}
}
// reveal / clipboard helpers used by doctor etc.
pub fn read_clipboard()->String{
    if let Ok(mut clip)=arboard::Clipboard::new(){ if let Ok(s)=clip.get_text(){ let s=s.trim().to_string(); if !s.is_empty(){return s;} } }
    #[cfg(target_os="macos")] let cmds:[(&str,&[&str]);1]=[("pbpaste",&[])];
    #[cfg(windows)] let cmds:[(&str,&[&str]);1]=[("powershell",&["-NoProfile","-Command","Get-Clipboard"])];
    #[cfg(not(any(target_os="macos",windows)))] let cmds:[(&str,&[&str]);3]=[("wl-paste",&["--no-newline"]),("xclip",&["-selection","clipboard","-o"]),("xsel",&["--clipboard","--output"])];
    for (cmd,args) in cmds{ if let Ok(o)=Command::new(cmd).args(args).output(){ let s=String::from_utf8_lossy(&o.stdout).trim().to_string(); if !s.is_empty(){return s;} } }
    String::new()
}
#[cfg(test)] mod tests{ use super::*;
 #[test] fn gallery_args(){ let p=crate::parser::parse_profile_input("https://www.tiktok.com/@u"); let a=build_gallery_dl_args(Path::new("/tmp/x/Videos"),"Videos",&p,None,None,false,Some(10),Some(1700000000),None,None); assert!(a.contains(&"-o".to_string())); assert!(a.iter().any(|x|x.contains("photos=false"))); assert_eq!(a.last().unwrap(),"https://www.tiktok.com/@u"); }
 #[test] fn yt_args(){ let a=build_yt_dlp_args(Path::new("/tmp/x/Videos"),Platform::Tiktok,"https://www.tiktok.com/@u",None,None,false,None,None,None); assert!(a.contains(&"--impersonate".to_string())); }
}