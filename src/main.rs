#![allow(dead_code)]
mod batch;
mod completion;
mod config;
mod cookies;
mod downloader;
mod engines;
mod extractors;
mod filters;
mod format;
mod http;
mod ledger;
mod notify;
mod parser;
mod paths;
mod pull;
mod tui;

use engines::{dispatch_download, read_clipboard, DispatchOptions, MediaTarget};
use ledger::{MediaLedger, TrackedProfileRecord};
use parser::{build_canonical_profile, parse_profile_input, ParsedProfile, Platform, SupportedPlatform};
use paths::resolve_default_download_dir;
use std::collections::HashSet;
use std::io::IsTerminal;
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

pub const VERSION:&str=env!("CARGO_PKG_VERSION");

const HELP:&str=r"
  Open Nami: bulk social media profile downloader for Instagram, TikTok, Facebook & X.

  Usage:
    $ open-nami                          Launch interactive TUI
    $ open-nami <profile-url-or-user>    Open directly to format picker
    $ open-nami pull [username]          Synchronize tracked profiles (or specific user)
    $ open-nami list                     List all tracked profiles in registry
    $ open-nami track <url-or-user>      Add creator profile to tracking registry
    $ open-nami untrack <username>       Remove creator from tracking without deleting files
    $ open-nami untrack --all            Remove all creators from tracking registry
    $ open-nami <url> --photos           Download photos directly
    $ open-nami <url> --videos           Download videos directly
    $ open-nami <url> --all              Download all media directly

  Options:
    -h, --help           Show this help message
    -v, --version        Show version
    --doctor             Run environment & dependency diagnostics
    -o, --output         Set custom output directory
    -w, --watch          Watch clipboard for profile links and auto-download
    -b, --batch <file>   Download multiple profiles listed in a text file (one URL/user per line)
    -p, --platform <name> Specify platform (instagram, tiktok, facebook, x) for @handles
    -U, --update         Update bundled engines (yt-dlp and gallery-dl) to latest release
    --update-ytdlp       Update only bundled yt-dlp binary
    --update-gallerydl   Update only bundled gallery-dl binary
    --theme              Set color theme (auto, light, or dark)
    --photos             Download photos only
    --videos             Download videos & reels only
    --stories            Download stories only (Instagram)
    --highlights         Download highlights only (Instagram)
    --all                Download all available media
    --since <date>       Filter posts on or after date (YYYY-MM-DD or 7d, 30d)
    --until <date>       Filter posts on or before date (YYYY-MM-DD)
    -l, --limit <n>      Limit maximum items to download
    --resume             Resume download from saved pagination checkpoint
    --write-metadata     Save post metadata & captions to sidecar .json files
    --no-track           Do not add downloaded profile to tracked history registry
    --completion         Generate shell completion script (bash, zsh, fish, powershell)

  Hotkeys in TUI:
    [Tab]            Paste from clipboard
    [↑ / ↓]          Navigate menus
    [Enter]          Submit / Start Download
    [^w]             Clipboard Watcher Radar
    [^b]             Batch Multi-Account Queue Manager
    [^s]             Settings & Preferences
    [^t]             Cycle theme (auto / light / dark)
    [m]              Toggle metadata sidecars (.json)
    [d]              Cycle date range filter (All / 24h / 7d / 30d)
    [l]              Cycle post download limit (All / 10 / 25 / 50 / 100)
    [r]              Toggle resumable checkpoints
    [o]              Open Downloads folder on completion
    [Esc]            Back / Exit
";

#[derive(Default)] struct ParsedCliArgs{
    initial_input:Option<String>, initial_choice:Option<MediaTarget>, output_dir:Option<String>, theme_mode:Option<String>,
    is_watch:bool, batch_file:Option<String>, cli_platform:Option<SupportedPlatform>, invalid_platform:Option<String>,
    since:Option<String>, until:Option<String>, limit:Option<u64>, is_resume:bool, write_metadata:Option<bool>, no_track:bool,
}
fn parse_platform_value(raw:Option<&str>)->(Option<SupportedPlatform>,Option<String>){
    let val=raw.unwrap_or("").trim().to_lowercase();
    match val.as_str(){ "instagram"=> (Some(SupportedPlatform::Instagram),None), "tiktok"=> (Some(SupportedPlatform::Tiktok),None), "facebook"=> (Some(SupportedPlatform::Facebook),None), "x"=> (Some(SupportedPlatform::X),None), _=>(None,Some(raw.unwrap_or("").to_string())) }
}
fn is_theme_mode(v:&str)->bool{ matches!(v,"auto"|"light"|"dark") }
fn parse_cli_args(args:&[String])->ParsedCliArgs{
    let mut p=ParsedCliArgs::default();
    let mut i=0;
    while i<args.len(){
        let arg=&args[i];
        let next=|i:&mut usize|->Option<String>{ *i+=1; args.get(*i).cloned() };
        if arg=="-o"||arg=="--output"{ p.output_dir=next(&mut i); }
        else if let Some(v)=arg.strip_prefix("--output="){ p.output_dir=Some(v.to_string()); }
        else if arg=="-w"||arg=="--watch"{ p.is_watch=true; }
        else if arg=="--theme"{ if let Some(v)=next(&mut i){ let v=v.trim().to_lowercase(); if is_theme_mode(&v){p.theme_mode=Some(v);} } }
        else if let Some(v)=arg.strip_prefix("--theme="){ let v=v.trim().to_lowercase(); if is_theme_mode(&v){p.theme_mode=Some(v);} }
        else if arg=="--photos"{p.initial_choice=Some(MediaTarget::Photos);}
        else if arg=="--videos"{p.initial_choice=Some(MediaTarget::Videos);}
        else if arg=="--stories"{p.initial_choice=Some(MediaTarget::Stories);}
        else if arg=="--highlights"{p.initial_choice=Some(MediaTarget::Highlights);}
        else if arg=="--all"{p.initial_choice=Some(MediaTarget::All);}
        else if arg=="--since"{p.since=next(&mut i);}
        else if let Some(v)=arg.strip_prefix("--since="){p.since=Some(v.to_string());}
        else if arg=="--until"{p.until=next(&mut i);}
        else if let Some(v)=arg.strip_prefix("--until="){p.until=Some(v.to_string());}
        else if arg=="-l"||arg=="--limit"{ if let Some(v)=next(&mut i){ if let Ok(n)=v.parse::<u64>(){ if n>0{p.limit=Some(n);} } } }
        else if let Some(v)=arg.strip_prefix("--limit="){ if let Ok(n)=v.parse::<u64>(){ if n>0{p.limit=Some(n);} } }
        else if arg=="--resume"{p.is_resume=true;}
        else if arg=="--write-metadata"{p.write_metadata=Some(true);}
        else if arg=="--no-track"{p.no_track=true;}
        else if arg=="-b"||arg=="--batch"{p.batch_file=next(&mut i);}
        else if let Some(v)=arg.strip_prefix("--batch="){p.batch_file=Some(v.to_string());}
        else if arg=="-p"||arg=="--platform"{ let raw=next(&mut i); let (valid,invalid)=parse_platform_value(raw.as_deref()); if valid.is_some(){p.cli_platform=valid;}else{p.invalid_platform=invalid;} }
        else if let Some(v)=arg.strip_prefix("--platform="){ let (valid,invalid)=parse_platform_value(Some(v)); if valid.is_some(){p.cli_platform=valid;}else{p.invalid_platform=invalid;} }
        else if !arg.starts_with('-')&&p.initial_input.is_none(){ p.initial_input=Some(arg.clone()); }
        i+=1;
    }
    p
}
pub fn resolve_direct_download_profile(input:&str,cli_platform:Option<SupportedPlatform>)->(ParsedProfile,bool){
    let parsed=parse_profile_input(input);
    if parsed.platform==Platform::Unknown&&!parsed.username.is_empty(){
        let platform=cli_platform.unwrap_or(SupportedPlatform::Instagram);
        return (build_canonical_profile(platform,&parsed.username,Some(input)), cli_platform.is_none());
    }
    (parsed,false)
}
pub fn format_tracked_profiles_table(profiles:&[TrackedProfileRecord])->String{
    if profiles.is_empty(){ return "No tracked profiles found. Download profiles first, or use open-nami <url> to start tracking.".to_string(); }
    let headers=["Platform","Username","Target","Media","Last Synced","Directory"];
    let rows:Vec<Vec<String>>=profiles.iter().map(|p|{
        let last=if p.last_pulled_at.is_empty(){"Never".to_string()}else{p.last_pulled_at.chars().take(16).collect::<String>().replace('T'," ")};
        vec![p.platform.clone(),format!("@{}",p.username),if p.choice.is_empty(){"all".into()}else{p.choice.clone()},p.media_count.to_string(),last,p.target_dir.clone()]
    }).collect();
    let widths:Vec<usize>=headers.iter().enumerate().map(|(i,h)| std::cmp::max(h.len(),rows.iter().map(|r|r[i].len()).max().unwrap_or(0))).collect();
    let pad=|s:&str,w:usize| format!("{}{}",s," ".repeat(w.saturating_sub(s.len())));
    let header=headers.iter().enumerate().map(|(i,h)|pad(h,widths[i])).collect::<Vec<_>>().join("  ");
    let divider=widths.iter().map(|w|"─".repeat(*w)).collect::<Vec<_>>().join("  ");
    let mut out=format!("\n  Tracked Profiles ({}):\n\n  {}\n  {}\n",profiles.len(),header,divider);
    for r in &rows{ out.push_str(&format!("  {}\n",r.iter().enumerate().map(|(i,c)|pad(c,widths[i])).collect::<Vec<_>>().join("  "))); }
    out.push('\n'); out
}
fn handle_list(ledger:&MediaLedger)->String{ format_tracked_profiles_table(&ledger.get_tracked_profiles()) }
fn handle_untrack(username:Option<String>,ledger:&MediaLedger)->(bool,String){
    let Some(raw)=username else{ return (false,"Please provide a username to untrack (e.g. open-nami untrack selenagomez) or use --all to clear tracked registry.".into()); };
    let clean=raw.trim().trim_start_matches('@').to_string();
    if clean.is_empty(){ return (false,"Please provide a username to untrack (e.g. open-nami untrack selenagomez) or use --all to clear tracked registry.".into()); }
    if clean=="--all"||clean=="-a"{
        let count=ledger.get_tracked_profiles().len();
        ledger.clear_tracked_profiles();
        return (true,format!("Cleared {} tracked {} from registry. Downloaded media files preserved on disk.",count,if count==1{"profile"}else{"profiles"}));
    }
    let profiles=ledger.get_tracked_profiles();
    let Some(target)=profiles.iter().find(|p|p.username.eq_ignore_ascii_case(&clean)) else{ return (false,format!("Profile \"@{}\" is not in the tracked registry.",clean)); };
    ledger.untrack_profile(&target.platform,&target.username);
    (true,format!("Untracked @{} from registry. Downloaded media files preserved on disk.",target.username))
}
fn handle_track(target:Option<String>,ledger:&MediaLedger)->(bool,String){
    let Some(raw)=target else{ return (false,"Please provide a profile link or username to track (e.g. open-nami track selenagomez).".into()); };
    if raw.trim().is_empty(){ return (false,"Please provide a profile link or username to track (e.g. open-nami track selenagomez).".into()); }
    let clean_t=raw.trim();
    let mut parsed=parse_profile_input(clean_t);
    if parsed.platform==Platform::Unknown&&!parsed.username.is_empty(){ parsed=build_canonical_profile(SupportedPlatform::Instagram,&parsed.username,Some(clean_t)); }
    if parsed.platform==Platform::Unknown||parsed.username.is_empty(){ return (false,format!("Could not parse profile from \"{}\". Please provide a full URL or @username.",clean_t)); }
    let target_dir=resolve_default_download_dir(parsed.platform.as_str(),&parsed.username,None);
    let disk=ledger::count_media_files_in_dir(&target_dir);
    let last=if disk.last_mtime_ms>0{chrono::DateTime::from_timestamp_millis(disk.last_mtime_ms).map(|d|d.to_rfc3339()).unwrap_or_else(ledger::now_iso)}else{ledger::now_iso()};
    ledger.track_profile(&TrackedProfileRecord{platform:parsed.platform.as_str().into(),username:parsed.username.to_lowercase(),profile_url:if parsed.clean_url.is_empty(){format!("https://{}.com/{}",parsed.platform.as_str(),parsed.username)}else{parsed.clean_url.clone()},target_dir:target_dir.to_string_lossy().to_string(),choice:if disk.choice.is_empty(){"all".into()}else{disk.choice.clone()},last_pulled_at:last,media_count:disk.count,status:Some("ok".into())});
    (true,format!("Tracked @{} ({}){}.",parsed.username,parsed.platform.as_str(),if disk.count>0{format!(" with {} existing media files on disk",disk.count)}else{String::new()}))
}
fn handle_pull_cli(pull_args:&[String],ledger:&MediaLedger)->i32{
    let (mut target,mut choice,mut output_dir,mut platform,mut early)=(None::<String>,None::<MediaTarget>,None::<String>,None::<SupportedPlatform>,None::<u32>);
    let mut i=0;
    while i<pull_args.len(){
        let arg=&pull_args[i];
        match arg.as_str(){
            "--photos"=>choice=Some(MediaTarget::Photos), "--videos"=>choice=Some(MediaTarget::Videos), "--stories"=>choice=Some(MediaTarget::Stories), "--highlights"=>choice=Some(MediaTarget::Highlights), "--all"=>choice=Some(MediaTarget::All),
            "-o"|"--output"=>{i+=1;output_dir=pull_args.get(i).cloned();}
            "-p"|"--platform"=>{i+=1;platform=pull_args.get(i).and_then(|v|SupportedPlatform::from_str_pub(v));}
            "--early-exit"=>{i+=1; if let Some(v)=pull_args.get(i).and_then(|s|s.parse::<u32>().ok()){ if v>0{early=Some(v);} } }
            _=>{
                if let Some(v)=arg.strip_prefix("--output="){output_dir=Some(v.to_string());}
                else if let Some(v)=arg.strip_prefix("--platform="){platform=SupportedPlatform::from_str_pub(v);}
                else if let Some(v)=arg.strip_prefix("--early-exit="){ if let Ok(n)=v.parse::<u32>(){if n>0{early=Some(n);}} }
                else if !arg.starts_with('-')&&target.is_none(){target=Some(arg.clone());}
            }
        }
        i+=1;
    }
    println!("\n  \x1b[36mOpen Nami\x1b[0m: Profile Synchronization (v{})",VERSION);
    if let Some(t)=&target{println!("  \x1b[90mTarget creator:\x1b[0m @{}",t.trim_start_matches('@'));}
    if let Some(c)=choice{println!("  \x1b[90mTarget media:\x1b[0m {}",c.as_str());}
    println!();
    let cancelled=Arc::new(AtomicBool::new(false));
    let opts=pull::PullOptions{target,profiles:None,platform,choice,output_dir,early_exit_threshold:early.unwrap_or(5),min_delay_ms:2000,max_delay_ms:3000,cancelled};
    let result=pull::dispatch_pull(&opts,ledger,
        &mut |p,idx,total|{ println!("\x1b[36m[{}/{}]\x1b[0m \x1b[1m@{}\x1b[0m on \x1b[35m{}\x1b[0m…",idx+1,total,p.username,p.platform); },
        &mut |_p,prog|{ if let Some(f)=&prog.current_file{ print!("\r  \x1b[90m→ {}\x1b[0m\x1b[K",&f.chars().take(60).collect::<String>()); use std::io::Write; let _=std::io::stdout().flush(); } },
        &mut |r,_,_|{ print!("\r\x1b[K"); println!("  \x1b[32m✓ @{}:\x1b[0m {} new items downloaded ({} skipped)\n",r.profile.username,r.downloaded,r.skipped); },
        &mut |p,e|{ print!("\r\x1b[K"); eprintln!("  \x1b[31m✗ @{}:\x1b[0m {}\n",p.username,e); });
    if result.total==0{ println!("No tracked profiles found to synchronize. Run `open-nami <url>` to download and track a profile."); return 0; }
    println!("\x1b[1mSync completed:\x1b[0m {} up-to-date, {} failed of {} total profiles.",result.succeeded,result.failed,result.total);
    println!("\x1b[32mTotal new media:\x1b[0m {} downloaded ({} skipped).",result.total_downloaded,result.total_skipped);
    if result.failed>0{1}else{0}
}
fn doctor_check_binary(bin:&str)->bool{
    let flag=if bin=="ffmpeg"{"-version"}else{"--version"};
    if engines::command_works(bin,&[flag]){return true;}
    if bin=="gallery-dl"||bin=="yt-dlp"{
        let (cmd,base)=engines::resolve_engine_command(bin);
        let mut args=base.clone(); args.push(flag.into());
        let arg_refs:Vec<&str>=args.iter().map(|s|s.as_str()).collect();
        if engines::command_works(&cmd,&arg_refs){return true;}
        return false;
    }
    false
}
fn doctor_cookie_ok(plat:Platform,pref:&str)->bool{
    if cookies::find_cookie_file(plat,None).is_some(){ return true; }
    if pref.eq_ignore_ascii_case("none"){ return false; }
    let probe=std::env::temp_dir().join(format!("open-nami-doctor-{}-{}.txt",plat.as_str(),std::process::id()));
    let mut ok=false;
    if cookies::export_cookies_for_platform(pref,plat.as_str(),&probe){
        ok=std::fs::metadata(&probe).map(|m|m.len()>20).unwrap_or(false);
    }
    let _=std::fs::remove_file(&probe);
    if !ok{
        if let Some(db)=cookies::detect_system_default_browser(){ if db.engine!="firefox"{ ok=db.available; } }
    }
    ok
}
fn run_doctor()->i32{
    let bridge_pref=config::load_config().cookies_from_browser;
    let platforms=[("instagram",Platform::Instagram),("tiktok",Platform::Tiktok),("facebook",Platform::Facebook),("x",Platform::X)];
    // All probes concurrently: network (update+announcement), engine spawns, cookie exports.
    let (update,announcement,engine_results,cookie_results)=std::thread::scope(|s|{
        let u=s.spawn(||notify::check_for_update(VERSION));
        let a=s.spawn(||notify::fetch_and_dismiss_announcement(VERSION));
        let eh:Vec<_>=["gallery-dl","yt-dlp","ffmpeg"].iter().map(|bin|{ let bin=*bin; s.spawn(move||(bin,doctor_check_binary(bin))) }).collect();
        let ch:Vec<_>=platforms.iter().map(|(_n,plat)|{ let plat=*plat; let pref=bridge_pref.clone(); s.spawn(move||doctor_cookie_ok(plat,&pref)) }).collect();
        (
            u.join().unwrap_or(notify::UpdateInfo{latest_version:None,last_checked:0,update_available:false}),
            a.join().unwrap_or(None),
            eh.into_iter().map(|h|h.join().unwrap_or(("?",false))).collect::<Vec<_>>(),
            ch.into_iter().map(|h|h.join().unwrap_or(false)).collect::<Vec<_>>(),
        )
    });
    let update_text=if update.update_available{ if let Some(v)=&update.latest_version{format!("\x1b[33m(update available: v{})\x1b[0m",v)}else{"(latest)".into()} } else {"\x1b[32m(latest)\x1b[0m".into()};
    println!("\n  \x1b[36mOpen Nami Doctor\x1b[0m (v{} {})\n",VERSION,update_text);
    let rust_ver=std::process::Command::new("rustc").arg("--version").output().map(|o|String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default(); let rust_ver=if rust_ver.is_empty(){format!("open-nami v{} (Rust)",VERSION)}else{rust_ver};
    println!("  \x1b[1mRuntime:\x1b[0m {}",rust_ver);
    let mut storage_ok=false;
    {
        let test_dir=paths::get_open_nami_dir();
        if std::fs::create_dir_all(&test_dir).is_ok(){
            let f=test_dir.join(format!(".doctor_test_{}",std::process::id()));
            if std::fs::write(&f,"ok").is_ok(){ let _=std::fs::remove_file(&f); storage_ok=true; }
        }
    }
    println!("  \x1b[1mStorage:\x1b[0m {}",if storage_ok{"\x1b[32m✓ Ready\x1b[0m"}else{"\x1b[31m✗ Inaccessible\x1b[0m"});
    println!("  \x1b[1mEngines:\x1b[0m");
    for (bin,ok) in &engine_results{
        println!("    {} {}",if *ok{"\x1b[32m✓\x1b[0m"}else{"\x1b[31m✗\x1b[0m"},bin);
    }
    println!("  \x1b[1mCookies:\x1b[0m");
    for ((name,_plat),ok) in platforms.iter().zip(cookie_results.iter()){
        println!("    {} {}",if *ok{"\x1b[32m✓\x1b[0m"}else{"\x1b[90m○\x1b[0m"},name);
    }
    if let Some(a)=announcement{
        let tag=match a.level.as_deref(){Some("warning")=>"UPDATE",Some("alert")=>"ALERT",_=>"INFO"};
        let color=match a.level.as_deref(){Some("warning")|Some("alert")=>"\x1b[33m",_=>"\x1b[36m"};
        println!("\n  {}[{}]\x1b[0m \x1b[1m{}:\x1b[0m {}",color,tag,a.title,a.message);
        if let Some(u)=&a.url{println!("         \x1b[4m{}\x1b[0m",u);}
    }
    println!();
    0
}

fn main()->ExitCode{
    #[cfg(unix)] unsafe { libc::signal(libc::SIGPIPE, libc::SIG_DFL); }
    let args:Vec<String>=std::env::args().skip(1).collect();
    if args.iter().any(|a|a=="-h"||a=="--help"){ println!("{}",HELP); return ExitCode::from(0); }
    if args.iter().any(|a|a=="-v"||a=="--version"){ println!("open-nami v{}",VERSION); return ExitCode::from(0); }
    if args.iter().any(|a|a=="--doctor"){ return ExitCode::from(run_doctor() as u8); }
    if let Some(idx)=args.iter().position(|a|a=="--completion"||a.starts_with("--completion=")){
        let arg=&args[idx];
        let shell=if let Some(v)=arg.strip_prefix("--completion="){Some(v.to_string())}else{args.get(idx+1).cloned()};
        let shell=match shell{Some(s) if !s.starts_with('-')&&!s.is_empty()=>s,_=>{ eprintln!("Error: --completion requires a shell name (bash, zsh, fish, powershell)."); return ExitCode::from(1); }};
        match completion::generate_completion(&shell){ Ok(s)=>{println!("{}",s); return ExitCode::from(0);} Err(e)=>{eprintln!("Error: {}",e); return ExitCode::from(1);} }
    }
    if args.iter().any(|a|a=="-U"||a=="--update"||a=="--update-ytdlp"||a=="--update-gallerydl"){
        let do_yt=args.iter().any(|a|a=="-U"||a=="--update"||a=="--update-ytdlp");
        let do_gdl=args.iter().any(|a|a=="-U"||a=="--update"||a=="--update-gallerydl");
        let mut has_failure=false;
        if do_yt{
            match engines::update_yt_dlp(&mut |s|eprintln!("[open-nami] {}",s)){
                Ok(r)=>{ if r.updated{ if let Some(prev)=&r.previous_version{ if prev!=&r.current_version{println!("✓ yt-dlp updated: {} → {}",prev,r.current_version);}else{println!("✓ yt-dlp updated to version {}",r.current_version);} } else {println!("✓ yt-dlp updated to version {}",r.current_version);} } else {println!("✓ yt-dlp is already up to date (version {})",r.current_version);} }
                Err(e)=>{eprintln!("open-nami: yt-dlp update failed: {}",e);has_failure=true;}
            }
        }
        if do_gdl{
            match engines::update_gallery_dl(&mut |s|eprintln!("[open-nami] {}",s)){
                Ok(r)=>{ if r.updated{ if let Some(prev)=&r.previous_version{ if prev!=&r.current_version{println!("✓ gallery-dl updated: {} → {}",prev,r.current_version);}else{println!("✓ gallery-dl updated to version {}",r.current_version);} } else {println!("✓ gallery-dl updated to version {}",r.current_version);} } else {println!("✓ gallery-dl is already up to date (version {})",r.current_version);} }
                Err(e)=>{eprintln!("open-nami: gallery-dl update failed: {}",e);has_failure=true;}
            }
        }
        return ExitCode::from(if has_failure{1}else{0});
    }
    if args.get(0).map(|s|s.as_str())==Some("list"){
        let ledger=MediaLedger::new_default(); println!("{}",handle_list(&ledger)); return ExitCode::from(0);
    }
    if args.get(0).map(|s|s.as_str())==Some("track"){
        let ledger=MediaLedger::new_default(); let (ok,msg)=handle_track(args.get(1).cloned(),&ledger);
        if ok{println!("{}",msg);ExitCode::from(0)}else{eprintln!("{}",msg);ExitCode::from(1)}
    } else if args.get(0).map(|s|s.as_str())==Some("untrack"){
        let ledger=MediaLedger::new_default(); let target=args.get(1).cloned().or_else(||args.get(2).cloned().filter(|a|a.starts_with('-')));
        let (ok,msg)=handle_untrack(target,&ledger);
        if ok{println!("{}",msg);ExitCode::from(0)}else{eprintln!("{}",msg);ExitCode::from(1)}
    } else if matches!(args.get(0).map(|s|s.as_str()),Some("pull")|Some("sync")){
        let ledger=MediaLedger::new_default(); ExitCode::from(handle_pull_cli(&args[1..],&ledger) as u8)
    } else {
        run_main_flow(args)
    }
}
fn run_main_flow(args:Vec<String>)->ExitCode{
    let parsed=parse_cli_args(&args);
    if let Some(inv)=&parsed.invalid_platform{ eprintln!("open-nami: invalid platform \"{}\". Supported: instagram, tiktok, facebook, x.",inv); return ExitCode::from(1); }
    let cfg=config::load_config();
    let effective_wm=parsed.write_metadata.or(cfg.write_metadata);
    let effective_limit=parsed.limit.or(cfg.default_limit);
    let effective_theme=parsed.theme_mode.clone().unwrap_or_else(||cfg.theme.clone().filter(|t|is_theme_mode(t)).unwrap_or_else(||"auto".into()));
    let cancelled=Arc::new(AtomicBool::new(false));
    if parsed.is_watch{
        let choice=parsed.initial_choice.unwrap_or(MediaTarget::All);
        println!("\n  \x1b[36mOpen Nami\x1b[0m: Clipboard Watcher Active (v{})",VERSION);
        println!("  \x1b[90mTarget media:\x1b[0m \x1b[33m{}\x1b[0m",choice.as_str());
        if let Some(o)=&parsed.output_dir{println!("  \x1b[90mOutput directory:\x1b[0m {}",o);}
        println!("  \x1b[90mMonitoring clipboard for Instagram, TikTok, Facebook & X profiles…\x1b[0m");
        println!("  \x1b[90mPress Ctrl+C to stop.\x1b[0m\n");
        use std::io::Write;
        let ledger=MediaLedger::new_default();
        let mut last=String::new(); let mut processed:HashSet<String>=HashSet::new();
        loop{
            let text=read_clipboard().trim().to_string();
            if !text.is_empty()&&text!=last{
                last=text.clone();
                let p=parse_profile_input(&text);
                if p.platform!=Platform::Unknown&&!p.clean_url.is_empty()&&!processed.contains(&p.clean_url){
                    processed.insert(p.clean_url.clone());
                    println!("\n❯ \x1b[32mDetected:\x1b[0m @{} on \x1b[35m{}\x1b[0m",p.username,p.platform.as_str());
                    println!("  \x1b[90mDownloading {}…\x1b[0m",choice.as_str());
                    let target=resolve_default_download_dir(p.platform.as_str(),&p.username,parsed.output_dir.as_deref());
                    let opts=DispatchOptions{profile:p.clone(),choice,output_dir:Some(target),since:parsed.since.clone(),until:parsed.until.clone(),since_ts:None,until_ts:None,limit:effective_limit,resume:parsed.is_resume,write_metadata:effective_wm.unwrap_or(false),cookies_from_browser:None,no_track:parsed.no_track,early_exit_threshold:None,cancelled:cancelled.clone()};
                    let res=dispatch_download(&opts,&ledger,&mut |prog|{ print!("\r  \x1b[90m→ {}\x1b[0m\x1b[K",&prog.status_text.chars().take(70).collect::<String>()); let _=std::io::stdout().flush(); });
                    print!("\r\x1b[K");
                    println!("✓ \x1b[32mFinished @{}:\x1b[0m {} downloaded, {} skipped",p.username,res.downloaded_count,res.skipped_count);
                    println!("  \x1b[90mSaved to:\x1b[0m {}",res.output_dir.display());
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(1000));
        }
    }
    if let Some(batch_file)=&parsed.batch_file{
        let choice=parsed.initial_choice.unwrap_or(MediaTarget::All);
        println!("\n  \x1b[36mOpen Nami\x1b[0m: Batch Download Queue (v{})",VERSION);
        println!("  \x1b[90mBatch file:\x1b[0m {}",batch_file);
        println!("  \x1b[90mTarget media:\x1b[0m \x1b[33m{}\x1b[0m",choice.as_str());
        if let Some(o)=&parsed.output_dir{println!("  \x1b[90mOutput directory:\x1b[0m {}",o);}
        if let Some(l)=effective_limit{println!("  \x1b[90mPer-account limit:\x1b[0m {}",l);}
        println!();
        let ledger=MediaLedger::new_default();
        let opts=batch::BatchOptions{file_path:Some(batch_file.clone()),lines:None,choice,default_platform:Some(parsed.cli_platform.unwrap_or(SupportedPlatform::Instagram)),output_dir:parsed.output_dir.clone(),since:parsed.since.clone(),until:parsed.until.clone(),limit:effective_limit,resume:parsed.is_resume,write_metadata:effective_wm.unwrap_or(false),no_track:parsed.no_track,min_delay_ms:2000,max_delay_ms:5000,cancelled:cancelled.clone()};
        use std::io::Write;
        let result=batch::run_batch_queue(&opts,&ledger,
            &mut |it,idx,total|{ println!("\x1b[36m[{}/{}]\x1b[0m \x1b[1m@{}\x1b[0m on \x1b[35m{}\x1b[0m…",idx+1,total,it.profile.username,it.profile.platform.as_str()); },
            &mut |_it,prog|{ if let Some(f)=&prog.current_file{ print!("\r  \x1b[90m→ [{}] {}\x1b[0m\x1b[K",prog.job,&f.chars().take(60).collect::<String>()); let _=std::io::stdout().flush(); } },
            &mut |it,_,_|{ print!("\r\x1b[K"); println!("  \x1b[32m✓ @{}:\x1b[0m {} downloaded, {} skipped\n",it.profile.username,it.downloaded,it.skipped); },
            &mut |it,e|{ print!("\r\x1b[K"); eprintln!("  \x1b[31m✗ @{}:\x1b[0m {}\n",if it.profile.username.is_empty(){it.raw.clone()}else{it.profile.username.clone()},e); });
        return match result{
            Ok(r)=>{ println!("\x1b[1mBatch completed:\x1b[0m {} succeeded, {} failed of {} total accounts.",r.succeeded,r.failed,r.total); println!("\x1b[32mTotal media downloaded:\x1b[0m {} items ({} skipped).",r.total_downloaded,r.total_skipped); ExitCode::from(if r.failed>0{1}else{0}) }
            Err(e)=>{ eprintln!("open-nami batch error: {}",e); ExitCode::from(1) }
        };
    }
    // direct download
    if let (Some(choice),Some(input))=(parsed.initial_choice,parsed.initial_input.clone()){
        let (profile,defaulted)=resolve_direct_download_profile(&input,parsed.cli_platform);
        if profile.platform==Platform::Unknown||profile.clean_url.is_empty(){ eprintln!("open-nami: that doesn't look like a valid profile URL or username: {}",input); return ExitCode::from(1); }
        if defaulted{ println!("[open-nami] defaulting bare handle @{} to instagram (pass -p <platform> to override)",profile.username); }
        println!("[open-nami] downloading {} for @{} ({})…",choice.as_str(),profile.username,profile.platform.as_str());
        let target=resolve_default_download_dir(profile.platform.as_str(),&profile.username,parsed.output_dir.as_deref());
        let ledger=MediaLedger::new_default();
        let opts=DispatchOptions{profile:profile.clone(),choice,output_dir:Some(target),since:parsed.since.clone(),until:parsed.until.clone(),since_ts:None,until_ts:None,limit:effective_limit,resume:parsed.is_resume,write_metadata:effective_wm.unwrap_or(false),cookies_from_browser:None,no_track:parsed.no_track,early_exit_threshold:None,cancelled};
        let res=dispatch_download(&opts,&ledger,&mut |prog|{ if let Some(f)=&prog.current_file{ println!("[open-nami] [{}] {}",prog.job,f); } });
        for e in &res.errors{ eprintln!("✗ {}",e); }
        if res.success{ println!("✓ downloaded {} media items to {}",res.downloaded_count,res.output_dir.display()); }
        return ExitCode::from(if res.success{0}else{1});
    }
    // TUI
    if !std::io::stdout().is_terminal(){
        if parsed.initial_input.is_some(){
            eprintln!("open-nami: interactive mode requires a terminal. Pass a media flag to download headlessly, e.g. `open-nami {} --all`",parsed.initial_input.clone().unwrap_or_default());
            return ExitCode::from(1);
        }
        eprintln!("open-nami: interactive TUI requires a terminal.");
        return ExitCode::from(1);
    }
    let mut initial_input=parsed.initial_input.clone();
    if let Some(inp)=&initial_input.clone(){
        if parsed.cli_platform.is_some(){
            let (profile,_)=resolve_direct_download_profile(inp,parsed.cli_platform);
            if !profile.clean_url.is_empty(){ initial_input=Some(profile.clean_url); }
        }
    }
    let init=tui::InitialOptions{input:initial_input,choice:parsed.initial_choice,theme:effective_theme,output_dir:parsed.output_dir,since:parsed.since,until:parsed.until,limit:parsed.limit.or(cfg.default_limit),resume:parsed.is_resume,write_metadata:effective_wm,version:VERSION.to_string()};
    match tui::run_tui(init){ Ok(())=>ExitCode::from(0), Err(e)=>{ eprintln!("open-nami: {}",e); ExitCode::from(1) } }
}
#[cfg(test)] mod tests{ use super::*;
 #[test] fn args_parse(){ let a=parse_cli_args(&["@u".into(),"--photos".into(),"-l".into(),"25".into(),"--since=7d".into()]); assert_eq!(a.initial_input.as_deref(),Some("@u")); assert_eq!(a.initial_choice,Some(MediaTarget::Photos)); assert_eq!(a.limit,Some(25)); assert_eq!(a.since.as_deref(),Some("7d")); }
 #[test] fn table(){ let s=format_tracked_profiles_table(&[]); assert!(s.contains("No tracked")); }
}