use crate::engines::{dispatch_download, DispatchOptions, MediaTarget};
use crate::ledger::MediaLedger;
use crate::parser::{build_canonical_profile, parse_profile_input, ParsedProfile, SupportedPlatform};
use crate::paths::resolve_default_download_dir;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

#[derive(Debug,Clone)] pub struct BatchItem{ pub raw:String, pub profile:ParsedProfile, pub status:String, pub downloaded:usize, pub skipped:usize, pub error:Option<String> }
pub struct BatchOptions{
    pub file_path:Option<String>, pub lines:Option<Vec<String>>, pub choice:MediaTarget, pub default_platform:Option<SupportedPlatform>,
    pub output_dir:Option<String>, pub since:Option<String>, pub until:Option<String>, pub limit:Option<u64>, pub resume:bool, pub write_metadata:bool, pub no_track:bool,
    pub min_delay_ms:u64, pub max_delay_ms:u64, pub cancelled:Arc<AtomicBool>,
}
pub struct BatchResult{ pub total:usize, pub succeeded:usize, pub failed:usize, pub total_downloaded:usize, pub total_skipped:usize, pub items:Vec<BatchItem> }
pub fn parse_batch_content(content:&str)->Vec<String>{
    let mut out=Vec::new();
    for raw in content.lines(){
        let mut line=raw.trim().to_string();
        if line.is_empty()||line.starts_with('#')||line.starts_with("//"){continue;}
        if let Some(i)=line.find(" #"){line=line[..i].trim().to_string();}
        if let Some(i)=line.find(" //"){line=line[..i].trim().to_string();}
        if !line.is_empty(){out.push(line);}
    }
    out
}
pub fn load_batch_file(path:&str)->Result<Vec<String>,String>{
    let c=std::fs::read_to_string(path).map_err(|e|e.to_string())?; Ok(parse_batch_content(&c))
}
pub fn run_batch_queue(opts:&BatchOptions,ledger:&MediaLedger,on_start:&mut dyn FnMut(&BatchItem,usize,usize),on_progress:&mut dyn FnMut(&BatchItem,&crate::downloader::ProgressEvent),on_complete:&mut dyn FnMut(&BatchItem,usize,usize),on_error:&mut dyn FnMut(&BatchItem,&str))->Result<BatchResult,String>{
    let raw_entries=match (&opts.lines,&opts.file_path){ (Some(l),_)=>l.clone(), (None,Some(f))=>load_batch_file(f)?, (None,None)=>vec![] };
    let mut items:Vec<BatchItem>=raw_entries.iter().map(|raw|{
        let mut profile=parse_profile_input(raw);
        if let Some(dp)=opts.default_platform{ if profile.platform==crate::parser::Platform::Unknown&&!profile.username.is_empty(){ profile=build_canonical_profile(dp,&profile.username,Some(raw)); } }
        BatchItem{raw:raw.clone(),profile,status:"pending".into(),downloaded:0,skipped:0,error:None}
    }).collect();
    let (mut total_dl,mut total_sk,mut succeeded,mut failed)=(0usize,0usize,0usize,0usize);
    for i in 0..items.len(){
        if opts.cancelled.load(std::sync::atomic::Ordering::Relaxed){break;}
        items[i].status="running".into();
        if items[i].profile.platform==crate::parser::Platform::Unknown||items[i].profile.clean_url.is_empty(){
            items[i].status="failed".into(); items[i].error=Some(format!("Invalid profile URL or unsupported username: {}",items[i].raw)); failed+=1;
            let it=items[i].clone(); on_error(&it,it.error.as_deref().unwrap_or("error")); continue;
        }
        { let it=items[i].clone(); on_start(&it,i,items.len()); }
        let target=resolve_default_download_dir(items[i].profile.platform.as_str(),&items[i].profile.username,opts.output_dir.as_deref());
        let dopts=DispatchOptions{profile:items[i].profile.clone(),choice:opts.choice,output_dir:Some(target),since:opts.since.clone(),until:opts.until.clone(),since_ts:None,until_ts:None,limit:opts.limit,resume:opts.resume,write_metadata:opts.write_metadata,cookies_from_browser:None,no_track:opts.no_track,early_exit_threshold:None,cancelled:opts.cancelled.clone()};
        let item_raw=items[i].clone();
        let res=dispatch_download(&dopts,ledger,&mut |p|{ on_progress(&item_raw,&p); });
        items[i].downloaded=res.downloaded_count; items[i].skipped=res.skipped_count;
        total_dl+=res.downloaded_count; total_sk+=res.skipped_count;
        if res.success{items[i].status="success".into();succeeded+=1;}else{items[i].status="failed".into();items[i].error=Some(if res.errors.is_empty(){"Download failed".into()}else{res.errors.join("; ")});failed+=1;}
        { let it=items[i].clone(); on_complete(&it,i,items.len()); }
        if i+1<items.len()&&!opts.cancelled.load(std::sync::atomic::Ordering::Relaxed){
            let delay=if opts.max_delay_ms>opts.min_delay_ms{opts.min_delay_ms+(rand::random::<u64>()%(opts.max_delay_ms-opts.min_delay_ms))}else{opts.min_delay_ms};
            crate::http::sleep_ms(delay);
        }
    }
    Ok(BatchResult{total:items.len(),succeeded,failed,total_downloaded:total_dl,total_skipped:total_sk,items})
}
#[cfg(test)] mod tests{ use super::*; #[test] fn parse(){ assert_eq!(parse_batch_content("# c\n// c\nig:u # note\n\ntt:v // note\n"),vec!["ig:u".to_string(),"tt:v".to_string()]); } }