use crate::extractors::MediaItem;
use crate::http::HttpClient;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

pub const ARCHIVE_FILENAME:&str=".open-nami-archive.json";
pub const YTDLP_ARCHIVE_FILENAME:&str="archive_yt-dlp.txt";
pub const TEXT_ARCHIVE_FILENAME:&str="archive.txt";

pub fn extract_hashtags(caption:Option<&str>)->Vec<String>{
    let Some(cap)=caption else{return vec![];};
    let re=regex::Regex::new(r"#([\p{L}\p{N}_]+)").unwrap();
    let mut seen=HashSet::new(); let mut out=Vec::new();
    for c in re.captures_iter(cap){ let tag=c.get(1).unwrap().as_str().to_string(); if seen.insert(tag.clone()){out.push(tag);} }
    out
}
pub fn to_ytdlp_extractor(platform:Option<&str>)->&'static str{
    match platform.map(|s|s.to_lowercase()).as_deref(){ Some("x")=>"twitter", Some("instagram")=>"instagram", Some("tiktok")=>"tiktok", Some("facebook")=>"facebook", Some("twitter")=>"twitter", _=>"generic" }
}
pub fn load_archive(dest:&Path)->HashSet<String>{
    let mut archive=HashSet::new();
    if let Ok(raw)=std::fs::read_to_string(dest.join(ARCHIVE_FILENAME)){ if let Ok(v)=serde_json::from_str::<serde_json::Value>(&raw){ if let Some(arr)=v.as_array(){ for it in arr{ if let Some(s)=it.as_str(){archive.insert(s.to_string());} else {archive.insert(it.to_string());} } } } }
    for fname in [YTDLP_ARCHIVE_FILENAME,TEXT_ARCHIVE_FILENAME]{
        if let Ok(raw)=std::fs::read_to_string(dest.join(fname)){ for line in raw.lines(){ let l=line.trim(); if l.is_empty()||l.starts_with('#'){continue;} if let Some(last)=l.split_whitespace().last(){archive.insert(last.to_string());} } }
    }
    archive
}
pub fn save_archive(dest:&Path, archive:&HashSet<String>, platform:Option<&str>){
    let _=std::fs::create_dir_all(dest);
    let archive_path=dest.join(ARCHIVE_FILENAME); let tmp=dest.join(format!("{}.tmp",ARCHIVE_FILENAME));
    if let Ok(s)=serde_json::to_string(&archive.iter().collect::<Vec<_>>()){ let _=std::fs::write(&tmp,s); let _=std::fs::rename(&tmp,&archive_path); }
    let text_content:Vec<String>=archive.iter().map(|id|format!("{}\n",id)).collect();
    let _=std::fs::write(dest.join(TEXT_ARCHIVE_FILENAME),text_content.concat());
    // yt-dlp archive preserve existing, append `<extractor> <id>`
    let ytdlp_path=dest.join(YTDLP_ARCHIVE_FILENAME);
    let mut existing_lines:Vec<String>=Vec::new(); let mut existing_ids:HashSet<String>=HashSet::new();
    if let Ok(raw)=std::fs::read_to_string(&ytdlp_path){ for line in raw.lines(){ if line.trim().is_empty(){continue;} existing_lines.push(line.to_string()); if let Some(last)=line.split_whitespace().last(){existing_ids.insert(last.to_string());} } }
    let ext=to_ytdlp_extractor(platform);
    let mut changed=false;
    for id in archive{ if !existing_ids.contains(id){ existing_lines.push(format!("{} {}",ext,id)); changed=true; } }
    if changed||!ytdlp_path.exists(){ let _=std::fs::write(&ytdlp_path,existing_lines.join("\n")+(if existing_lines.is_empty(){""}else{"\n"})); }
}
#[derive(Debug,Clone,Serialize,Deserialize)] pub struct CarouselInfo{ pub id:String, pub index:i64, pub total:i64 }
#[derive(Debug,Clone,Serialize,Deserialize)] pub struct MediaMetadataSidecar{
    pub id:String,
    #[serde(skip_serializing_if="Option::is_none")] pub platform:Option<String>,
    #[serde(skip_serializing_if="Option::is_none")] pub author:Option<String>,
    pub url:String, pub filename:String, #[serde(rename="type")] pub typ:String, pub extension:String,
    #[serde(skip_serializing_if="Option::is_none")] pub caption:Option<String>,
    #[serde(skip_serializing_if="Option::is_none")] pub date:Option<i64>,
    #[serde(skip_serializing_if="Option::is_none")] pub iso_date:Option<String>,
    #[serde(skip_serializing_if="Option::is_none")] pub width:Option<i64>,
    #[serde(skip_serializing_if="Option::is_none")] pub height:Option<i64>,
    #[serde(rename="thumbnailUrl",skip_serializing_if="Option::is_none")] pub thumbnail_url:Option<String>,
    pub hashtags:Vec<String>,
    #[serde(skip_serializing_if="Option::is_none")] pub carousel:Option<CarouselInfo>,
    #[serde(skip_serializing_if="Option::is_none")] pub metadata:Option<serde_json::Value>,
    #[serde(rename="extractedAt")] pub extracted_at:String,
}
pub fn build_metadata_sidecar(item:&MediaItem,final_filename:&str,fb_platform:Option<&str>,fb_author:Option<&str>)->MediaMetadataSidecar{
    let clean_ext=item.extension.trim_start_matches('.'); let ext=if clean_ext.is_empty(){if item.typ=="video"{"mp4"}else{"jpg"}}else{clean_ext};
    let iso=item.date.and_then(|d|chrono::DateTime::from_timestamp(d,0)).map(|d|d.to_rfc3339());
    MediaMetadataSidecar{
        id:item.id.clone(), platform:item.platform.clone().or_else(||fb_platform.map(|s|s.to_string())), author:item.author.clone().or_else(||fb_author.map(|s|s.to_string())),
        url:item.url.clone(), filename:final_filename.to_string(), typ:item.typ.clone(), extension:ext.to_string(),
        caption:item.caption.clone(), date:item.date, iso_date:iso, width:item.width,height:item.height, thumbnail_url:item.thumbnail_url.clone(),
        hashtags:extract_hashtags(item.caption.as_deref()),
        carousel:match (&item.carousel_id,item.carousel_index,item.carousel_total){ (Some(id),Some(i),Some(t))=>Some(CarouselInfo{id:id.clone(),index:i,total:t}), _=>None },
        metadata:item.metadata.clone(), extracted_at:crate::ledger::now_iso(),
    }
}
pub fn write_metadata_sidecar(path:&Path,sidecar:&MediaMetadataSidecar,date:Option<i64>){
    let tmp=PathBuf::from(format!("{}.tmp",path.to_string_lossy()));
    if let Ok(s)=serde_json::to_string_pretty(sidecar){ let _=std::fs::write(&tmp,s); let _=std::fs::rename(&tmp,path); }
    if let Some(d)=date{ set_mtime(path,d); }
}
pub fn set_mtime(path:&Path,epoch_secs:i64){
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        if let Ok(c)=std::ffi::CString::new(path.as_os_str().as_bytes()){
            let times=[libc::timespec{tv_sec:epoch_secs as _,tv_nsec:0},libc::timespec{tv_sec:epoch_secs as _,tv_nsec:0}];
            unsafe { libc::utimensat(libc::AT_FDCWD,c.as_ptr(),times.as_ptr(),0); }
        }
    }
    #[cfg(not(unix))]
    { let _=(path,epoch_secs); }
}
#[derive(Debug,Clone)] pub struct ProgressEvent{ pub job:String, pub downloaded:usize, pub skipped:usize, pub current_file:Option<String>, pub file_path:Option<PathBuf>, pub status_text:String, pub item_id:Option<String> }
#[derive(Debug,Clone)] pub struct DownloadResult{ pub downloaded:usize, pub skipped:usize, pub errors:Vec<String> }
pub struct DownloadOptions{
    pub dest_dir:PathBuf,
    pub dest_dir_map:Option<HashMap<String,PathBuf>>, // photo/video -> dir
    pub cookie_path:Option<PathBuf>,
    pub referer:Option<String>,
    pub limit:Option<u64>,
    pub write_metadata:bool,
    pub default_platform:Option<String>,
    pub default_author:Option<String>,
}
pub fn sanitize_filename_component(s:&str)->String{
    s.chars().map(|c| if c=='<'||c=='>'||c==':'||c=='"'||c=='/'||c=='\\'||c=='|'||c=='?'||c=='*'||(c as u32)<0x20 {'_'} else {c}).collect()
}
pub fn download_media_items(items:Vec<MediaItem>, opts:&DownloadOptions, job_name:&str, on_progress:&mut dyn FnMut(ProgressEvent))->DownloadResult{
    let mut downloaded=0usize; let mut skipped=0usize; let mut errors=Vec::new();
    let mut http=HttpClient::new(None);
    if let Some(r)=&opts.referer{ http.set_header("Referer",r); }
    // archives per dest dir
    let mut archives:HashMap<PathBuf,HashSet<String>>=HashMap::new();
    for item in &items{
        if let Some(l)=opts.limit{ if downloaded as u64>=l{break;} }
        let dest_dir=if let Some(map)=&opts.dest_dir_map{ let key=if item.typ=="video"{"video"}else{"photo"}; map.get(key).cloned().unwrap_or_else(||opts.dest_dir.clone()) } else { opts.dest_dir.clone() };
        let archive=archives.entry(dest_dir.clone()).or_insert_with(||load_archive(&dest_dir));
        let ext=item.extension.trim_start_matches('.'); let ext=if ext.is_empty(){if item.typ=="video"{"mp4"}else{"jpg"}}else{ext};
        let filename=format!("{}.{}",sanitize_filename_component(&item.filename),ext);
        let file_path=dest_dir.join(&filename);
        // duplicate check by id/filename in archive
        if archive.contains(&item.id)||archive.contains(&filename){
            skipped+=1;
            on_progress(ProgressEvent{job:job_name.to_string(),downloaded,skipped,current_file:Some(filename.clone()),file_path:Some(file_path.clone()),status_text:format!("Skipped: {}",filename),item_id:Some(item.id.clone())});
            continue;
        }
        if file_path.exists(){
            // still count as skipped/record progress like engine Save? TS downloader records existing as skipped
            skipped+=1; archive.insert(item.id.clone()); archive.insert(filename.clone());
            on_progress(ProgressEvent{job:job_name.to_string(),downloaded,skipped,current_file:Some(filename.clone()),file_path:Some(file_path.clone()),status_text:format!("Skipped: {}",filename),item_id:Some(item.id.clone())});
            continue;
        }
        let _=std::fs::create_dir_all(&dest_dir);
        // download bytes (with cookie path)
        match http.request(reqwest::Method::GET,&item.url,None,None,opts.cookie_path.as_deref(),None,2,30000){
            Ok(resp)=>{
                let status=resp.status();
                if !status.is_success(){ errors.push(format!("HTTP {} for {}",status.as_u16(),item.filename)); continue; }
                match resp.bytes(){
                    Ok(bytes)=>{
                        let tmp_path=PathBuf::from(format!("{}.download",file_path.to_string_lossy()));
                        if let Err(e)=std::fs::write(&tmp_path,&bytes){ errors.push(e.to_string()); continue; }
                        if let Err(e)=std::fs::rename(&tmp_path,&file_path){ errors.push(e.to_string()); continue; }
                        if let Some(d)=item.date{ set_mtime(&file_path,d); }
                        if opts.write_metadata{
                            let sidecar_path=dest_dir.join(format!("{}.json",filename));
                            let sc=build_metadata_sidecar(item,&filename,opts.default_platform.as_deref(),opts.default_author.as_deref());
                            write_metadata_sidecar(&sidecar_path,&sc,item.date);
                        }
                        archive.insert(item.id.clone()); archive.insert(filename.clone());
                        downloaded+=1;
                        on_progress(ProgressEvent{job:job_name.to_string(),downloaded,skipped,current_file:Some(filename.clone()),file_path:Some(file_path.clone()),status_text:format!("Saved: {}",filename),item_id:Some(item.id.clone())});
                    }
                    Err(e)=>errors.push(e.to_string())
                }
            }
            Err(e)=>errors.push(e)
        }
    }
    for (dir,arch) in &archives{ save_archive(dir,arch,opts.default_platform.as_deref()); }
    DownloadResult{downloaded,skipped,errors}
}
#[cfg(test)] mod tests{ use super::*; #[test] fn tags(){ assert_eq!(extract_hashtags(Some("#hello world #cargo #hello")),vec!["hello".to_string(),"cargo".to_string()]); } }