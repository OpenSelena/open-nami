use crate::engines::{dispatch_download, DispatchOptions, MediaTarget};
use crate::ledger::{count_media_files_in_dir, MediaLedger, TrackedProfileRecord};
use crate::parser::{build_canonical_profile, parse_profile_input, SupportedPlatform};
use crate::paths::resolve_default_download_dir;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

#[derive(Debug,Clone)] pub struct PullItemResult{ pub profile:TrackedProfileRecord, pub status:String, pub downloaded:usize, pub skipped:usize, pub error:Option<String>, pub target_dir:String }
pub struct PullSummary{ pub total:usize, pub succeeded:usize, pub failed:usize, pub total_downloaded:usize, pub total_skipped:usize, pub items:Vec<PullItemResult> }
pub struct PullOptions{
    pub target:Option<String>, pub profiles:Option<Vec<TrackedProfileRecord>>, pub platform:Option<SupportedPlatform>, pub choice:Option<MediaTarget>,
    pub output_dir:Option<String>, pub early_exit_threshold:u32, pub min_delay_ms:u64, pub max_delay_ms:u64, pub cancelled:Arc<AtomicBool>,
}
pub fn dispatch_pull(opts:&PullOptions,ledger:&MediaLedger,on_start:&mut dyn FnMut(&TrackedProfileRecord,usize,usize),on_progress:&mut dyn FnMut(&TrackedProfileRecord,&crate::downloader::ProgressEvent),on_complete:&mut dyn FnMut(&PullItemResult,usize,usize),on_error:&mut dyn FnMut(&TrackedProfileRecord,&str))->PullSummary{
    let mut all:Vec<TrackedProfileRecord>=opts.profiles.clone().unwrap_or_else(||ledger.get_tracked_profiles());
    if let Some(p)=opts.platform{ all.retain(|x|x.platform==p.as_str()); }
    if let Some(target)=&opts.target{
        let raw=target.trim().trim_start_matches('@').to_lowercase();
        let filtered:Vec<_>=all.iter().filter(|p|p.username.to_lowercase()==raw||p.profile_url.to_lowercase().contains(&raw)).cloned().collect();
        if !filtered.is_empty(){all=filtered;}
        else {
            let parsed=parse_profile_input(target);
            if parsed.platform!=crate::parser::Platform::Unknown&&!parsed.username.is_empty(){
                let sp=parsed.platform.supported().unwrap();
                let fallback=resolve_default_download_dir(sp.as_str(),&parsed.username,opts.output_dir.as_deref());
                all=vec![TrackedProfileRecord{platform:sp.as_str().into(),username:parsed.username.to_lowercase(),profile_url:if parsed.clean_url.is_empty(){format!("https://{}.com/{}",sp.as_str(),parsed.username)}else{parsed.clean_url.clone()},target_dir:fallback.to_string_lossy().to_string(),choice:opts.choice.map(|c|c.as_str().to_string()).unwrap_or_else(||"all".into()),last_pulled_at:crate::ledger::now_iso(),media_count:0,status:None}];
            } else {all=vec![];}
        }
    }
    let mut items=Vec::new(); let (mut total_dl,mut total_sk,mut succeeded,mut failed)=(0usize,0usize,0usize,0usize);
    for i in 0..all.len(){
        if opts.cancelled.load(std::sync::atomic::Ordering::Relaxed){break;}
        let mut rec=all[i].clone();
        let target_dir=if let Some(o)=&opts.output_dir{resolve_default_download_dir(&rec.platform,&rec.username,Some(o))}else{std::path::PathBuf::from(&rec.target_dir)};
        let _=std::fs::create_dir_all(&target_dir);
        rec.target_dir=target_dir.to_string_lossy().to_string();
        on_start(&rec,i,all.len());
        let mut parsed=parse_profile_input(&rec.profile_url);
        if parsed.platform==crate::parser::Platform::Unknown||parsed.username.is_empty(){
            if let Some(sp)=SupportedPlatform::from_str_pub(&rec.platform){ parsed=build_canonical_profile(sp,&rec.username,Some(&rec.profile_url)); }
        }
        let choice=opts.choice.or_else(||MediaTarget::from_str(&rec.choice)).unwrap_or(MediaTarget::All);
        let dopts=DispatchOptions{profile:parsed,choice,output_dir:Some(target_dir.clone()),since:None,until:None,since_ts:None,until_ts:None,limit:None,resume:false,write_metadata:false,cookies_from_browser:None,no_track:true,early_exit_threshold:Some(opts.early_exit_threshold),cancelled:opts.cancelled.clone()};
        let rec_c=rec.clone();
        let res=dispatch_download(&dopts,ledger,&mut |p|{ on_progress(&rec_c,&p); });
        let status=if res.success||res.downloaded_count>0{"success"}else{"failed"};
        let item=PullItemResult{profile:rec.clone(),status:status.into(),downloaded:res.downloaded_count,skipped:res.skipped_count,error:if res.errors.is_empty(){None}else{Some(res.errors.join("; "))},target_dir:target_dir.to_string_lossy().to_string()};
        total_dl+=res.downloaded_count; total_sk+=res.skipped_count;
        if status=="success"{
            succeeded+=1;
            let disk=count_media_files_in_dir(&target_dir);
            let final_count=if disk.count>0{disk.count}else{rec.media_count+(res.downloaded_count as i64)};
            let mut updated=rec.clone(); updated.target_dir=target_dir.to_string_lossy().to_string(); updated.choice=choice.as_str().into(); updated.last_pulled_at=crate::ledger::now_iso(); updated.media_count=final_count; updated.status=Some("ok".into());
            ledger.track_profile(&updated);
            on_complete(&item,i,all.len());
        } else {
            failed+=1;
            let err=item.error.clone().unwrap_or_else(||"Download failed".into());
            let mut updated=rec.clone(); updated.target_dir=target_dir.to_string_lossy().to_string(); updated.last_pulled_at=crate::ledger::now_iso(); updated.status=Some("error".into());
            ledger.track_profile(&updated);
            on_error(&rec,&err);
        }
        items.push(item);
        if i+1<all.len()&&!opts.cancelled.load(std::sync::atomic::Ordering::Relaxed){
            let delay=opts.min_delay_ms+(rand::random::<u64>()%(opts.max_delay_ms.saturating_sub(opts.min_delay_ms).max(1)));
            crate::http::sleep_ms(delay);
        }
    }
    PullSummary{total:all.len(),succeeded,failed,total_downloaded:total_dl,total_skipped:total_sk,items}
}