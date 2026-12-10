use crate::batch::{run_batch_queue, BatchOptions};
use crate::config::{load_config, save_config, AppConfig};
use crate::engines::read_clipboard as read_clipboard_text;
use crate::engines::{dispatch_download, DispatchOptions, MediaTarget};
use crate::ledger::MediaLedger;
use crate::parser::{build_canonical_profile, parse_profile_input, ParsedProfile, Platform, SupportedPlatform};
use crate::paths::resolve_default_download_dir;
use crate::pull::{dispatch_pull, PullOptions};
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::execute;
use crossterm::terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen};
use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, BorderType, Clear, Paragraph};
use std::collections::HashSet;
use std::path::PathBuf;
use std::io::{self};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

pub struct InitialOptions{ pub input:Option<String>, pub choice:Option<MediaTarget>, pub theme:String, pub output_dir:Option<String>, pub since:Option<String>, pub until:Option<String>, pub limit:Option<u64>, pub resume:bool, pub write_metadata:Option<bool>, pub version:String }

#[derive(Clone,PartialEq)] enum View{ Input, Platform, Picking, Downloading, Complete, Error, Pull, Settings, Watcher, Batch }
enum DlMsg{ Progress(crate::downloader::ProgressEvent), Done(crate::engines::EngineResult), Failed(String) }
enum GenericMsg{ Line(String), Done }

#[derive(Clone,Copy,Default)]
struct MouseHit{ y:u16, x0:u16, x1:u16, kind:u8, idx:usize }
#[derive(Clone)]
struct SettingsReport{ gdl:bool, yt:bool, ff:bool, storage_ok:bool, cookies:Vec<String>, runtime:String }
struct App{
    view:View,
    input:String,
    profile:Option<ParsedProfile>,
    platform_cursor:usize,
    picking_cursor:usize,
    theme:String,
    output_dir:Option<String>,
    since:Option<String>, until:Option<String>, limit:Option<u64>, resume:bool,
    write_metadata:bool,
    version:String,
    // downloading
    dl_rx:Option<mpsc::Receiver<DlMsg>>,
    cancelled:Arc<AtomicBool>,
    dl_lines:Vec<String>,
    dl_downloaded:usize, dl_skipped:usize, dl_status:String,
    result:Option<crate::engines::EngineResult>,
    error_msg:String,
    // pull
    pull_profiles:Vec<crate::ledger::TrackedProfileRecord>,
    pull_cursor:usize,
    pull_selected:HashSet<usize>,
    pull_lines:Vec<String>,
    generic_rx:Option<mpsc::Receiver<GenericMsg>>,
    // settings
    set_cursor:usize,
    set_cookies_dir:String, set_browser:String, set_download_dir:String, set_write_meta:bool, set_limit:Option<u64>,
    set_saved_config:Option<AppConfig>,
    // watcher
    watch_choice_idx:usize,
    watch_meta:bool,
    watch_lines:Vec<String>,
    watch_last_clip:String,
    watch_processed:HashSet<String>,
    watch_last_poll:Instant,
    // batch
    batch_input:String,
    batch_focus_options:bool,
    batch_opt_cursor:usize,
    batch_choice_idx:usize,
    batch_date_idx:usize,
    batch_limit_idx:usize,
    batch_meta:bool,
    batch_resume:bool,
    batch_lines:Vec<String>,
    hits: std::cell::RefCell<Vec<MouseHit>>,
    tracked_count: usize,
    latest_version: Option<String>,
    announcement: Option<crate::notify::Announcement>,
    clipboard_offer: Option<String>,
    clip_poll: Instant,
    announce_shown: bool,
    dl_started: Option<Instant>,
    dl_job: String,
    dl_choice_label: String,
    dl_output_dir: Option<PathBuf>,
    has_checkpoint: bool,
    settings_report: Option<SettingsReport>,
    settings_browsers: Vec<String>,
    batch_platform_idx: usize,
}
const MEDIA_CHOICES:[(&str,MediaTarget,&str);5]=[
    ("[PHOTOS] Photos",MediaTarget::Photos,"Feed images and carousels"),
    ("[VIDEOS] Videos",MediaTarget::Videos,"Reels and timeline clips"),
    ("[STORIES] Stories",MediaTarget::Stories,"Active 24h stories (cookies required)"),
    ("[HIGHLIGHTS] Highlights",MediaTarget::Highlights,"Pinned profile highlights (cookies required)"),
    ("[EVERYTHING] Everything",MediaTarget::All,"All available media"),
];
const PLATFORMS:[(&str,SupportedPlatform);4]=[("Instagram",SupportedPlatform::Instagram),("TikTok",SupportedPlatform::Tiktok),("Facebook",SupportedPlatform::Facebook),("X",SupportedPlatform::X)];
const WATCH_CHOICES:[MediaTarget;5]=[MediaTarget::All,MediaTarget::Photos,MediaTarget::Videos,MediaTarget::Stories,MediaTarget::Highlights];
const DATE_PRESETS:[Option<&str>;5]=[None,Some("24h"),Some("7d"),Some("30d"),Some("2024")];
const LIMIT_PRESETS:[Option<u64>;6]=[None,Some(10),Some(25),Some(50),Some(100),Some(24)];

fn brand()->Color{ Color::Rgb(193,95,60) }
fn theme_colors(mode:&str)->(Color,Color){
    match mode{ "light"=>(Color::Rgb(24,24,27),Color::Rgb(82,82,91)), "dark"=>(Color::White,Color::Rgb(161,161,170)), _=>(Color::Reset,Color::DarkGray) }
}
fn centered_rect(percent_x:u16,percent_y:u16,r:Rect)->Rect{
    let popup_layout=Layout::default().direction(Direction::Vertical).constraints([Constraint::Percentage((100-percent_y)/2),Constraint::Percentage(percent_y),Constraint::Percentage((100-percent_y)/2)]).split(r);
    Layout::default().direction(Direction::Horizontal).constraints([Constraint::Percentage((100-percent_x)/2),Constraint::Percentage(percent_x),Constraint::Percentage((100-percent_x)/2)]).split(popup_layout[1])[1]
}
fn panel_block(title:String,fg:Color,bg:Color)->Block<'static>{
    Block::default().borders(Borders::ALL).border_type(BorderType::Rounded).style(Style::default().bg(bg)).border_style(Style::default().fg(brand())).title(Line::from(Span::styled(title,Style::default().fg(fg).bg(bg).add_modifier(Modifier::BOLD))))
}

impl App{
    fn new(init:InitialOptions)->Self{
        let cfg=load_config();
        let tracked_count={ let l=MediaLedger::new_default(); l.get_tracked_profiles().len() };
        let latest_version=crate::notify::get_cached_update_info(&init.version).filter(|u|u.update_available).and_then(|u|u.latest_version);
        let announcement=crate::notify::get_cached_announcement(&init.version);
        App{ view:View::Input, input:init.input.unwrap_or_default(), profile:None, platform_cursor:0, picking_cursor:0,
            theme:init.theme, output_dir:init.output_dir, since:init.since, until:init.until, limit:init.limit, resume:init.resume,
            write_metadata:init.write_metadata.unwrap_or(cfg.write_metadata.unwrap_or(false)), version:init.version,
            dl_rx:None, cancelled:Arc::new(AtomicBool::new(false)), dl_lines:vec![], dl_downloaded:0, dl_skipped:0, dl_status:String::new(), result:None, error_msg:String::new(),
            pull_profiles:vec![], pull_cursor:0, pull_selected:HashSet::new(), pull_lines:vec![], generic_rx:None,
            set_cursor:0, set_cookies_dir:cfg.cookies_dir.clone().unwrap_or_default(), set_browser:cfg.cookies_from_browser.clone(), set_download_dir:cfg.download_dir.clone().unwrap_or_default(), set_write_meta:cfg.write_metadata.unwrap_or(false), set_limit:cfg.default_limit,
            set_saved_config:None,
            watch_choice_idx:0, watch_meta:false, watch_lines:vec!["Watcher armed. Copy a profile URL…".into()], watch_last_clip:String::new(), watch_processed:HashSet::new(), watch_last_poll:Instant::now(),
            batch_input:String::new(), batch_focus_options:false, batch_opt_cursor:0, batch_choice_idx:4, batch_date_idx:0, batch_limit_idx:0, batch_meta:false, batch_resume:false, batch_lines:vec![], hits: std::cell::RefCell::new(Vec::new()), tracked_count, latest_version, announcement, clipboard_offer:None, clip_poll:Instant::now()-Duration::from_secs(2), announce_shown:false, dl_started:None, dl_job:String::new(), dl_choice_label:String::new(), dl_output_dir:None, has_checkpoint:false, settings_report:None, settings_browsers:Vec::new(), batch_platform_idx:0 }
    }
    fn refresh_tracked_count(&mut self){ let l=MediaLedger::new_default(); self.tracked_count=l.get_tracked_profiles().len(); }
    fn update_checkpoint_flag(&mut self){
        self.has_checkpoint=false;
        if let Some(pr)=&self.profile{
            let dir=resolve_default_download_dir(pr.platform.as_str(),&pr.username,self.output_dir.as_deref());
            if let Some(cp)=crate::ledger::load_file_checkpoint(&dir){ if !cp.completed&&!cp.cursors.is_empty(){ self.has_checkpoint=true; } }
        }
    }
    fn cycle_batch_option(&mut self,idx:usize){
        match idx{
            0=>self.batch_platform_idx=(self.batch_platform_idx+1)%4,
            1=>self.batch_choice_idx=(self.batch_choice_idx+1)%WATCH_CHOICES.len(),
            2=>self.batch_limit_idx=(self.batch_limit_idx+1)%LIMIT_PRESETS.len(),
            3=>self.batch_date_idx=(self.batch_date_idx+1)%DATE_PRESETS.len(),
            4=>self.batch_meta=!self.batch_meta,
            5=>self.batch_resume=!self.batch_resume,
            _=>{}
        }
    }
    fn refresh_pull(&mut self){
        let ledger=MediaLedger::new_default();
        self.pull_profiles=ledger.get_tracked_profiles();
        if self.pull_cursor>=self.pull_profiles.len()&&!self.pull_profiles.is_empty(){self.pull_cursor=self.pull_profiles.len()-1;}
    }
    fn open_pull(&mut self){ self.refresh_pull(); self.pull_lines.clear(); self.view=View::Pull; }
    fn open_settings(&mut self){
        let cfg=load_config();
        self.set_cookies_dir=cfg.cookies_dir.clone().unwrap_or_default(); self.set_browser=cfg.cookies_from_browser.clone(); self.set_download_dir=cfg.download_dir.clone().unwrap_or_default(); self.set_write_meta=cfg.write_metadata.unwrap_or(self.write_metadata); self.set_limit=cfg.default_limit;
        self.set_saved_config=Some(cfg);
        self.set_cursor=0;
        let mut opts=vec!["auto".to_string(),"none".to_string()];
        for b in crate::cookies::list_detected_browsers(){ if b.available{ opts.push(b.id); } }
        self.settings_browsers=opts;
        self.settings_report=Some(compute_settings_report(&self.set_cookies_dir));
        self.view=View::Settings;
    }
    fn save_settings(&mut self){
        let mut cfg=self.set_saved_config.clone().unwrap_or_default();
        cfg.theme=cfg.theme.clone();
        cfg.cookies_dir=if self.set_cookies_dir.trim().is_empty(){None}else{Some(self.set_cookies_dir.trim().to_string())};
        cfg.cookies_from_browser=self.set_browser.clone();
        cfg.download_dir=if self.set_download_dir.trim().is_empty(){None}else{Some(self.set_download_dir.trim().to_string())};
        cfg.write_metadata=Some(self.set_write_meta); cfg.default_limit=self.set_limit;
        save_config(&cfg);
        self.write_metadata=self.set_write_meta;
        if self.limit.is_none(){self.limit=self.set_limit;}
        self.view=View::Input;
    }
    fn cycle_browser(&mut self,dir:i32){
        let opts=if self.settings_browsers.is_empty(){vec!["auto".to_string(),"none".to_string()]}else{self.settings_browsers.clone()};
        let cur=self.set_browser.to_lowercase(); let idx=opts.iter().position(|o|o.to_lowercase()==cur).unwrap_or(0);
        let n=opts.len() as i32; let ni=((idx as i32+dir)%n+n)%n; self.set_browser=opts[ni as usize].clone();
    }
    fn submit_input(&mut self){
        let text=self.input.trim().to_string(); if text.is_empty(){return;}
        let parsed=parse_profile_input(&text);
        if parsed.platform==Platform::Unknown{
            if !parsed.username.is_empty(){ self.profile=Some(parsed); self.platform_cursor=0; self.view=View::Platform; }
            else { self.error_msg=format!("That doesn't look like a valid profile URL or username: {}",text); self.view=View::Error; }
        } else {
            self.profile=Some(parsed); self.picking_cursor=0; self.update_checkpoint_flag(); self.view=View::Picking;
        }
    }
    fn start_download(&mut self,choice:MediaTarget){
        let Some(profile)=self.profile.clone() else{return;};
        let output_dir=self.output_dir.clone(); let since=self.since.clone(); let until=self.until.clone(); let limit=self.limit; let resume=self.resume; let wm=self.write_metadata;
        let target_dir=resolve_default_download_dir(profile.platform.as_str(),&profile.username,output_dir.as_deref());
        let dl_out_clone=target_dir.clone(); let (tx,rx)=mpsc::channel::<DlMsg>();
        let cancelled=Arc::new(AtomicBool::new(false)); self.cancelled=cancelled.clone();
        std::thread::spawn(move||{
            let ledger=MediaLedger::new_default();
            let opts=DispatchOptions{profile:profile.clone(),choice,output_dir:Some(target_dir),since,until,since_ts:None,until_ts:None,limit,resume,write_metadata:wm,cookies_from_browser:None,no_track:false,early_exit_threshold:None,cancelled:cancelled.clone()};
            let tx2=tx.clone();
            let res=dispatch_download(&opts,&ledger,&mut move |p|{ let _=tx2.send(DlMsg::Progress(p)); });
            let _=tx.send(DlMsg::Done(res));
        });
        self.dl_started=Some(Instant::now()); self.dl_job=String::new(); self.dl_choice_label=choice.subdir_name().to_string(); self.dl_output_dir=Some(dl_out_clone); self.dl_rx=Some(rx); self.dl_lines.clear(); self.dl_downloaded=0; self.dl_skipped=0; self.dl_status="starting…".into(); self.result=None; self.view=View::Downloading;
    }
    fn start_pull_thread(&mut self){
        // profiles already consumed approach: re-derive from pull state
        let selected:Vec<crate::ledger::TrackedProfileRecord>=self.pull_profiles.iter().enumerate().filter(|(i,_)|self.pull_selected.contains(i)).map(|(_,p)|p.clone()).collect();
        let profiles=if selected.is_empty(){self.pull_profiles.clone()}else{selected};
        let (tx,rx)=mpsc::channel::<GenericMsg>(); self.generic_rx=Some(rx);
        let cancelled=self.cancelled.clone();
        std::thread::spawn(move||{
            let ledger=MediaLedger::new_default();
            let opts=PullOptions{target:None,profiles:Some(profiles),platform:None,choice:None,output_dir:None,early_exit_threshold:5,min_delay_ms:2000,max_delay_ms:3000,cancelled};
            let tx_s=tx.clone(); let tx_p=tx.clone(); let tx_c=tx.clone(); let tx_e=tx.clone();
            let summary=dispatch_pull(&opts,&ledger,
                &mut move |p,i,t|{ let _=tx_s.send(GenericMsg::Line(format!("[{}/{}] @{} on {}…",i+1,t,p.username,p.platform))); },
                &mut move |_p,prog|{ if let Some(f)=&prog.current_file{ let _=tx_p.send(GenericMsg::Line(format!("  → {}",f))); } },
                &mut move |r,_,_|{ let _=tx_c.send(GenericMsg::Line(format!("✓ @{}: {} downloaded ({} skipped)",r.profile.username,r.downloaded,r.skipped))); },
                &mut move |p,e|{ let _=tx_e.send(GenericMsg::Line(format!("✗ @{}: {}",p.username,e))); });
            let _=tx.send(GenericMsg::Line(format!("Pull complete: {} succeeded, {} failed, {} downloaded",summary.succeeded,summary.failed,summary.total_downloaded)));
            let _=tx.send(GenericMsg::Done);
        });
    }
    fn start_batch(&mut self){
        let file=self.batch_input.trim().to_string();
        if file.is_empty(){self.batch_lines.push("Enter a batch file path (or paste lines then Enter).".into());self.batch_focus_options=true;return;}
        let choice=WATCH_CHOICES[self.batch_choice_idx]; // reuse ordering all/photos/videos...
        let date_preset=DATE_PRESETS[self.batch_date_idx];
        let (since,until)=if let Some(d)=date_preset{ if d.len()==4{(Some(d.to_string()),Some(d.to_string()))}else{(Some(d.to_string()),None)} } else {(None,None)};
        let limit=LIMIT_PRESETS[self.batch_limit_idx];
        let (tx,rx)=mpsc::channel::<GenericMsg>(); self.generic_rx=Some(rx);
        self.batch_lines.push(format!("Batch: {} → {}",file,choice.as_str()));
        let cancelled=self.cancelled.clone(); let meta=self.batch_meta; let resume=self.batch_resume;
        let is_file=std::path::Path::new(&file).exists();
        let batch_platform=[SupportedPlatform::Instagram,SupportedPlatform::Tiktok,SupportedPlatform::Facebook,SupportedPlatform::X][self.batch_platform_idx];
        let inline_lines=if is_file{None}else{Some(crate::batch::parse_batch_content(&file))};
        std::thread::spawn(move||{
            let ledger=MediaLedger::new_default();
            let opts=BatchOptions{file_path:if is_file{Some(file)}else{None},lines:inline_lines,choice,default_platform:Some(batch_platform),output_dir:None,since,until,limit,resume,write_metadata:meta,no_track:false,min_delay_ms:2000,max_delay_ms:5000,cancelled};
            let tx_s=tx.clone(); let tx_p=tx.clone(); let tx_c=tx.clone(); let tx_e=tx.clone();
            match run_batch_queue(&opts,&ledger,
                &mut move |it,i,t|{ let _=tx_s.send(GenericMsg::Line(format!("[{}/{}] @{} on {}…",i+1,t,it.profile.username,it.profile.platform.as_str()))); },
                &mut move |_it,p|{ if let Some(f)=&p.current_file{ let _=tx_p.send(GenericMsg::Line(format!("  → [{}] {}",p.job,f))); } },
                &mut move |it,_,_|{ let _=tx_c.send(GenericMsg::Line(format!("✓ @{}: {} downloaded, {} skipped",it.profile.username,it.downloaded,it.skipped))); },
                &mut move |it,e|{ let _=tx_e.send(GenericMsg::Line(format!("✗ @{}: {}",it.profile.username,e))); }) {
                Ok(r)=>{ let _=tx.send(GenericMsg::Line(format!("Batch complete: {} succeeded, {} failed of {} ({} downloaded)",r.succeeded,r.failed,r.total,r.total_downloaded))); }
                Err(e)=>{ let _=tx.send(GenericMsg::Line(format!("Batch error: {}",e))); }
            }
            let _=tx.send(GenericMsg::Done);
        });
    }
    fn poll_watcher(&mut self){
        if self.view!=View::Watcher{return;}
        if self.watch_last_poll.elapsed()<Duration::from_millis(800){return;}
        self.watch_last_poll=Instant::now();
        let text=read_clipboard_text().trim().to_string();
        if text.is_empty()||text==self.watch_last_clip{return;}
        self.watch_last_clip=text.clone();
        let parsed=parse_profile_input(&text);
        if parsed.platform==Platform::Unknown||parsed.clean_url.is_empty(){return;}
        if self.watch_processed.contains(&parsed.clean_url){return;}
        self.watch_processed.insert(parsed.clean_url.clone());
        let choice=WATCH_CHOICES[self.watch_choice_idx]; let wm=self.watch_meta;
        self.watch_lines.push(format!("Detected @{} on {} → downloading {}…",parsed.username,parsed.platform.as_str(),choice.as_str()));
        let (tx,_rx)=mpsc::channel::<GenericMsg>();
        // keep watcher receiver separate: reuse dl_rx with synthetic messages via thread sending DlMsg
        let (dtx,drx)=mpsc::channel::<DlMsg>(); self.dl_rx=Some(drx);
        let cancelled=self.cancelled.clone();
        std::thread::spawn(move||{
            let ledger=MediaLedger::new_default();
            let target=resolve_default_download_dir(parsed.platform.as_str(),&parsed.username,None);
            let opts=DispatchOptions{profile:parsed.clone(),choice,output_dir:Some(target),since:None,until:None,since_ts:None,until_ts:None,limit:None,resume:false,write_metadata:wm,cookies_from_browser:None,no_track:false,early_exit_threshold:None,cancelled};
            let tx2=dtx.clone();
            let res=dispatch_download(&opts,&ledger,&mut move |p|{ let _=tx2.send(DlMsg::Progress(p)); });
            let _=dtx.send(DlMsg::Done(res));
            let _=tx.send(GenericMsg::Done);
        });
    }
    fn drain_channels(&mut self){
        // download channel
        let mut done_result:Option<crate::engines::EngineResult>=None;
        let mut failed_msg:Option<String>=None;
        if let Some(rx)=&self.dl_rx{
            while let Ok(msg)=rx.try_recv(){
                match msg{
                    DlMsg::Progress(p)=>{
                        self.dl_job=p.job.clone(); self.dl_downloaded=p.downloaded; self.dl_skipped=p.skipped; self.dl_status=p.status_text.clone();
                        if self.view==View::Watcher{
                            if !p.status_text.is_empty(){ self.watch_lines.push(format!("  → {}",p.status_text)); if self.watch_lines.len()>40{self.watch_lines.remove(0);} }
                        } else {
                            let line=format!("[{}] {} (↓{} · skipped {})",p.job,p.status_text,p.downloaded,p.skipped);
                            if self.dl_lines.last().map(|l|l!=&line).unwrap_or(true){self.dl_lines.push(line);}
                            if self.dl_lines.len()>60{self.dl_lines.remove(0);}
                        }
                    }
                    DlMsg::Done(r)=>{ done_result=Some(r); }
                    DlMsg::Failed(e)=>{ failed_msg=Some(e); }
                }
            }
        }
        if let Some(r)=done_result{
            self.dl_rx=None;
            if self.view==View::Watcher{
                self.watch_lines.push(format!("Finished: {} downloaded, {} skipped → {}",r.downloaded_count,r.skipped_count,r.output_dir.display()));
            } else {
                self.refresh_tracked_count(); self.result=Some(r); self.view=View::Complete;
            }
        }
        if let Some(e)=failed_msg{ self.error_msg=e; if self.view!=View::Watcher{self.view=View::Error;} }
        // generic channel (pull/batch)
        let mut generic_done=false;
        if let Some(rx)=&self.generic_rx{
            while let Ok(msg)=rx.try_recv(){
                match msg{ GenericMsg::Line(l)=>{
                    if self.view==View::Batch{self.batch_lines.push(l);} else {self.pull_lines.push(l);}
                } GenericMsg::Done=>{generic_done=true;} }
            }
        }
        if generic_done{ self.generic_rx=None; }
    }
    fn go_back(&mut self){
        match self.view{
            View::Input=>{},
            View::Platform=>{self.view=View::Input;},
            View::Picking=>{self.view=View::Input;self.profile=None;},
            View::Downloading=>{self.cancelled.store(true,Ordering::Relaxed);},
            View::Complete|View::Error=>{self.view=View::Input;self.input.clear();self.profile=None;self.result=None;},
            View::Pull|View::Settings|View::Watcher|View::Batch=>{self.view=View::Input;},
        }
    }
}

pub fn run_tui(init:InitialOptions)->io::Result<()>{
    enable_raw_mode()?;
    let mut stdout=io::stdout();
    execute!(stdout,EnterAlternateScreen,crossterm::event::EnableMouseCapture)?;
    let backend=CrosstermBackend::new(stdout);
    let mut terminal=Terminal::new(backend)?;
    let mut app=App::new(init);
    if !app.input.is_empty(){ app.submit_input(); }
    loop{
        let _=terminal.draw(|f|draw(f,&app));
        app.drain_channels();
        app.poll_watcher();
        if app.view==View::Input && app.clip_poll.elapsed()>=Duration::from_millis(1000){
            app.clip_poll=Instant::now();
            let text=read_clipboard_text();
            app.clipboard_offer=if app.input.is_empty() && !text.trim().is_empty(){ let pr=parse_profile_input(text.trim()); if pr.platform!=Platform::Unknown&&!pr.clean_url.is_empty(){Some(text.trim().to_string())}else{None} }else{None};
        }
        if app.announcement.is_some() && !app.announce_shown{
            app.announce_shown=true;
            if let Some(a)=&app.announcement{ let id=a.id.clone(); crate::notify::dismiss_announcement(&id); }
        }
        if event::poll(Duration::from_millis(100))?{
            let ev=event::read()?;
            if let Event::Key(key)=ev{
                if key.kind!=KeyEventKind::Press{continue;}
                let ctrl=key.modifiers.contains(KeyModifiers::CONTROL);
                // global theme
                if ctrl&&key.code==KeyCode::Char('t'){ app.theme=match app.theme.as_str(){"auto"=>"light".into(),"light"=>"dark".into(),_=>"auto".into()}; continue; }
                if ctrl&&key.code==KeyCode::Char('c'){ app.cancelled.store(true,Ordering::Relaxed); break; }
                match app.view.clone(){
                    View::Input=>{
                        if ctrl&&key.code==KeyCode::Char('w'){
                            if app.input.is_empty(){app.view=View::Watcher;app.watch_last_poll=Instant::now();}
                            else { // word rubout
                                let trimmed=app.input.trim_end().to_string(); if let Some(pos)=trimmed.rfind(' '){app.input.truncate(pos+1);}else{app.input.clear();}
                            }
                        } else if ctrl&&key.code==KeyCode::Char('b'){app.batch_lines.clear();app.view=View::Batch;}
                        else if ctrl&&key.code==KeyCode::Char('s'){app.open_settings();}
                        else if (ctrl&&key.code==KeyCode::Char('p'))||(key.code==KeyCode::Char('p')&&app.input.is_empty()){app.open_pull();}
                        else if key.code==KeyCode::Tab{ let clip=read_clipboard_text(); if !clip.trim().is_empty(){app.input=clip.trim().to_string();} }
                        else if key.code==KeyCode::Enter{app.submit_input();}
                        else if key.code==KeyCode::Backspace{app.input.pop();}
                        else if let KeyCode::Char(c)=key.code{ if !ctrl{app.input.push(c);} }
                        else if key.code==KeyCode::Esc{break;}
                    }
                    View::Platform=>{
                        match key.code{ KeyCode::Up=>app.platform_cursor=app.platform_cursor.saturating_sub(1), KeyCode::Down=>app.platform_cursor=(app.platform_cursor+1)%4, KeyCode::Enter=>{ if let Some(mut p)=app.profile.clone(){ let sp=PLATFORMS[app.platform_cursor].1; p=build_canonical_profile(sp,&p.username,Some(&p.raw_input)); app.profile=Some(p); app.picking_cursor=0; app.update_checkpoint_flag(); app.view=View::Picking; } }, KeyCode::Esc=>app.go_back(), _=>{} }
                    }
                    View::Picking=>{
                        match key.code{ KeyCode::Up=>app.picking_cursor=app.picking_cursor.saturating_sub(1), KeyCode::Down=>{ let n=app.profile.as_ref().map(|pr|picking_options_for(pr.platform).len()).unwrap_or(3); app.picking_cursor=(app.picking_cursor+1)%n; }, KeyCode::Enter=>{ let items=app.profile.as_ref().map(|pr|picking_options_for(pr.platform)).unwrap_or_default(); if let Some(it)=items.get(app.picking_cursor){ let ch=it.0; app.start_download(ch); } }, KeyCode::Esc=>app.go_back(), _=>{} }
                    }
                    View::Downloading=>{
                        if key.code==KeyCode::Esc||(ctrl&&key.code==KeyCode::Char('c')){app.cancelled.store(true,Ordering::Relaxed);}
                    }
                    View::Complete=>{
                        if key.code==KeyCode::Char('o'){ if let Some(r)=&app.result{ let _=std::process::Command::new("xdg-open").arg(&r.output_dir).spawn(); #[cfg(target_os="macos")] let _=std::process::Command::new("open").arg(&r.output_dir).spawn(); } }
                        else if key.code==KeyCode::Enter||key.code==KeyCode::Esc{app.go_back();}
                    }
                    View::Error=>{ if key.code==KeyCode::Esc||key.code==KeyCode::Enter{app.go_back();} }
                    View::Pull=>{
                        match key.code{
                            KeyCode::Up=>app.pull_cursor=app.pull_cursor.saturating_sub(1),
                            KeyCode::Down=>{ if !app.pull_profiles.is_empty(){app.pull_cursor=(app.pull_cursor+1)%app.pull_profiles.len();} }
                            KeyCode::Char(' ')=>{ if app.pull_selected.contains(&app.pull_cursor){app.pull_selected.remove(&app.pull_cursor);}else{app.pull_selected.insert(app.pull_cursor);} }
                            KeyCode::Char('a')=>{ if app.pull_selected.len()==app.pull_profiles.len(){app.pull_selected.clear();}else{app.pull_selected=(0..app.pull_profiles.len()).collect();} }
                            KeyCode::Char('d')=>{ if !app.pull_profiles.is_empty(){ let ledger=MediaLedger::new_default(); let p=app.pull_profiles[app.pull_cursor].clone(); ledger.untrack_profile(&p.platform,&p.username); app.pull_lines.push(format!("Untracked @{}",p.username)); app.refresh_pull(); } }
                            KeyCode::Char('c')=>{ let ledger=MediaLedger::new_default(); ledger.clear_tracked_profiles(); app.pull_lines.push("Cleared all tracked profiles (files kept).".into()); app.refresh_pull(); }
                            KeyCode::Enter=>{ app.start_pull_thread(); }
                            KeyCode::Esc=>app.go_back(),
                            _=>{}
                        }
                    }
                    View::Settings=>{
                        if ctrl&&key.code==KeyCode::Char('s'){app.save_settings();}
                        else if key.code==KeyCode::Esc{app.view=View::Input;}
                        else if key.code==KeyCode::Tab||key.code==KeyCode::Down{app.set_cursor=(app.set_cursor+1)%5;}
                        else if key.code==KeyCode::Up{app.set_cursor=(app.set_cursor+4)%5;}
                        else if key.code==KeyCode::Enter{
                            match app.set_cursor{0=>app.set_cursor=1,2=>app.set_cursor=3,1=>app.cycle_browser(1),3=>app.set_write_meta=!app.set_write_meta,4=>{let opts:[Option<u64>;5]=[None,Some(10),Some(25),Some(50),Some(100)];let idx=opts.iter().position(|o|*o==app.set_limit).unwrap_or(0);app.set_limit=opts[(idx+1)%5];},_=>{}}
                        }
                        else if key.code==KeyCode::Backspace{
                            match app.set_cursor{0=>{app.set_cookies_dir.pop();},2=>{app.set_download_dir.pop();},_=>{}}
                        }
                        else if key.code==KeyCode::Char(' '){
                            match app.set_cursor{
                                0=>app.set_cookies_dir.push(' '),
                                1=>app.cycle_browser(1),
                                2=>app.set_download_dir.push(' '),
                                3=>app.set_write_meta=!app.set_write_meta,
                                4=>{let opts:[Option<u64>;5]=[None,Some(10),Some(25),Some(50),Some(100)];let idx=opts.iter().position(|o|*o==app.set_limit).unwrap_or(0);app.set_limit=opts[(idx+1)%5];}
                                _=>{}
                            }
                        }
                        else if let KeyCode::Char(c)=key.code{
                            if !ctrl{ match app.set_cursor{0=>app.set_cookies_dir.push(c),2=>app.set_download_dir.push(c),_=>{}} }
                        }
                    }
                    View::Watcher=>{
                        match key.code{
                            KeyCode::Char('c')=>app.watch_choice_idx=(app.watch_choice_idx+1)%WATCH_CHOICES.len(),
                            KeyCode::Char('m')=>app.watch_meta=!app.watch_meta,
                            KeyCode::Char('o')=>{ let _=std::process::Command::new("xdg-open").arg(crate::paths::resolve_download_base_dir(None)).spawn(); }
                            KeyCode::Esc=>app.go_back(),
                            _=>{}
                        }
                    }
                    View::Batch=>{
                        if !app.batch_focus_options{
                            match key.code{
                                KeyCode::Tab|KeyCode::Down=>app.batch_focus_options=true,
                                KeyCode::Backspace=>{app.batch_input.pop();},
                                KeyCode::Enter=>{app.start_batch();},
                                KeyCode::Esc=>app.go_back(),
                                KeyCode::Char('v') if ctrl=>{ let clip=read_clipboard_text(); if !clip.trim().is_empty(){app.batch_input=clip.trim().to_string();} }
                                KeyCode::Char(c)=>{ if !ctrl{app.batch_input.push(c);} }
                                _=>{}
                            }
                        } else {
                            match key.code{
                                KeyCode::Tab=>app.batch_focus_options=false, KeyCode::Down=>app.batch_opt_cursor=(app.batch_opt_cursor+1)%6, KeyCode::Up=>app.batch_opt_cursor=(app.batch_opt_cursor+5)%6,
                                KeyCode::Char('p')=>app.cycle_batch_option(0), KeyCode::Char('c')=>app.cycle_batch_option(1),
                                KeyCode::Char('d')=>app.cycle_batch_option(3),
                                KeyCode::Char('l')=>app.cycle_batch_option(2),
                                KeyCode::Char('m')=>app.cycle_batch_option(4),
                                KeyCode::Char('r')=>app.cycle_batch_option(5),
                                KeyCode::Enter=>app.start_batch(),
                                KeyCode::Esc=>app.go_back(),
                                _=>{}
                            }
                        }
                    }
                }
} else if let Event::Mouse(mouse)=ev {
                if mouse.kind==crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left){
                    let hit_opt={ let borrowed=app.hits.borrow(); borrowed.iter().find(|h|h.y==mouse.row&&mouse.column>=h.x0&&mouse.column<h.x1).cloned() };
                    if let Some(hit)=hit_opt{
                        match hit.kind{
                            0=>{ app.platform_cursor=hit.idx; if let Some(mut prof)=app.profile.clone(){ let sp=PLATFORMS[hit.idx].1; prof=build_canonical_profile(sp,&prof.username,Some(&prof.raw_input)); app.profile=Some(prof); app.picking_cursor=0; app.update_checkpoint_flag(); app.view=View::Picking; } }
                            1=>{ app.picking_cursor=hit.idx; let items=app.profile.as_ref().map(|pr|picking_options_for(pr.platform)).unwrap_or_default(); if let Some(it)=items.get(hit.idx){ let ch=it.0; app.start_download(ch); } }
                            2=>{ app.pull_cursor=hit.idx; if app.pull_selected.contains(&hit.idx){app.pull_selected.remove(&hit.idx);}else{app.pull_selected.insert(hit.idx);} }
                            3=>{ app.set_cursor=hit.idx; }
                            4=>{ if hit.idx==6{ app.start_batch(); } else if hit.idx==7{ app.batch_focus_options=false; } else { app.batch_focus_options=true; app.batch_opt_cursor=hit.idx; app.cycle_batch_option(hit.idx); } }
                            5=>{ match hit.idx{0=>app.watch_choice_idx=(app.watch_choice_idx+1)%WATCH_CHOICES.len(),1=>app.watch_meta=!app.watch_meta,2=>{let _=std::process::Command::new("xdg-open").arg(crate::paths::resolve_download_base_dir(None)).spawn();},_=>{}} }
                            6=>{ match hit.idx{0=>{ if let Some(r)=&app.result{ let _=std::process::Command::new("xdg-open").arg(&r.output_dir).spawn(); } },1=>app.go_back(),_=>{}} }
                            _=>{}
                        }
                    }
                }
            }
        }
        if app.view==View::Complete&&app.result.is_none()&&app.dl_rx.is_none(){}
    };
    disable_raw_mode()?;
    execute!(terminal.backend_mut(),LeaveAlternateScreen,crossterm::event::DisableMouseCapture)?;
    terminal.show_cursor()?;
    Ok(())
}

const LOGO_ART:[&str;3]=[
    "█▀█ █▀█ █▀▀ █▀▄█  █▀▄█ █▀█ █▀▄▀█ ▀█▀",
    "█ ▓ █▀▓ █▀▓ █  ▓  █  ▓ █▀█ █ ▓ █  ▓ ",
    "▀▀▀ ▀   ▀▀▀ ▀  ▀  ▀  ▀ ▀ ▀ ▀   ▀ ▀▀▀",
];
const TAGLINE:&str="grab any profile. paste. download. done.";

#[derive(Clone,Copy)]
struct UiTheme{ primary:Color, gray:Color, bg:Color, dark:Color, dim:bool, inverse:bool }
fn ui_theme(mode:&str)->UiTheme{
    match mode{
        "light"=>UiTheme{primary:Color::Rgb(24,24,27),gray:Color::Rgb(82,82,91),bg:Color::Rgb(255,255,255),dark:Color::Rgb(255,255,255),dim:false,inverse:false},
        "dark"=>UiTheme{primary:Color::Rgb(255,255,255),gray:Color::Rgb(161,161,170),bg:Color::Rgb(24,24,27),dark:Color::Rgb(24,24,27),dim:false,inverse:false},
        _=>UiTheme{primary:Color::White,gray:Color::DarkGray,bg:Color::Black,dark:Color::Black,dim:true,inverse:true},
    }
}
fn brand_color()->Color{ Color::Rgb(193,95,60) }
fn sp(text:&str,fg:Color,bg:Color,mods:Modifier)->Span<'static>{ Span::styled(text.to_string(),Style::default().fg(fg).bg(bg).add_modifier(mods)) }
fn dim_mod(th:&UiTheme)->Modifier{ if th.dim{Modifier::DIM}else{Modifier::empty()} }
fn centered_line(spans:Vec<Span<'static>>,area_w:usize,bg:Color)->Line<'static>{
    let l=Line::from(spans); let w=l.width(); let pad=area_w.saturating_sub(w)/2;
    let mut out=vec![Span::styled(" ".repeat(pad),Style::default().bg(bg))]; out.extend(l.spans.into_iter()); Line::from(out)
}
fn block_line(spans:Vec<Span<'static>>,area_w:usize,block_w:usize,bg:Color)->Line<'static>{
    let pad=area_w.saturating_sub(block_w)/2;
    let mut out=vec![Span::styled(" ".repeat(pad),Style::default().bg(bg))]; out.extend(spans); Line::from(out)
}
fn blank_line(bg:Color)->Line<'static>{ Line::from(Span::styled(" ",Style::default().bg(bg))) }

fn framed_input_lines(th:&UiTheme,title:&str,width:usize,button:Option<&str>,input_spans:Vec<Span<'static>>,input_width:usize)->Vec<Line<'static>>{
    let inner=width.saturating_sub(2);
    let tail=inner.saturating_sub(title.chars().count()+3);
    let mut top=vec![sp("╭─ ",th.gray,th.bg,dim_mod(th)),sp(title,th.primary,th.bg,Modifier::empty()),sp(" ",th.gray,th.bg,dim_mod(th)),sp(&format!("{}{}","─".repeat(tail),if button.is_some(){"─"}else{"╮"}),th.gray,th.bg,dim_mod(th))];
    let mut mid=vec![sp("│ ",th.gray,th.bg,dim_mod(th)),sp("❯ ",th.primary,th.bg,Modifier::empty())];
    mid.extend(input_spans);
    let used=4+input_width;
    if button.is_some(){
        let pad=width.saturating_sub(used);
        mid.push(sp(&" ".repeat(pad),th.primary,th.bg,Modifier::empty()));
        let bw=button.unwrap().chars().count()+4;
        top.push(sp(&"▄".repeat(bw),th.primary,th.bg,Modifier::BOLD));
        if th.inverse{
            mid.push(Span::styled(format!("  {}  ",button.unwrap()),Style::default().add_modifier(Modifier::REVERSED|Modifier::BOLD)));
        } else {
            mid.push(sp(&format!("  {}  ",button.unwrap()),th.dark,th.primary,Modifier::BOLD));
        }
        let bot=vec![sp(&format!("╰{}─","─".repeat(inner)),th.gray,th.bg,dim_mod(th)),sp(&"▀".repeat(bw),th.primary,th.bg,Modifier::BOLD)];
        return vec![Line::from(top),Line::from(mid),Line::from(bot)];
    } else {
        let pad=width.saturating_sub(used+2);
        mid.push(sp(&" ".repeat(pad),th.primary,th.bg,Modifier::empty()));
        mid.push(sp(" │",th.gray,th.bg,dim_mod(th)));
        let bot=vec![sp(&format!("╰{}╯","─".repeat(inner)),th.gray,th.bg,dim_mod(th))];
        return vec![Line::from(top),Line::from(mid),Line::from(bot)];
    }
}
fn panel_lines(th:&UiTheme,title:&str,width:usize,content:Vec<Line<'static>>)->Vec<Line<'static>>{
    let inner=width.saturating_sub(2);
    let tail=inner.saturating_sub(title.chars().count()+3);
    let mut out=vec![Line::from(vec![sp("╭─ ",th.gray,th.bg,dim_mod(th)),sp(title,th.primary,th.bg,Modifier::empty()),sp(" ",th.gray,th.bg,dim_mod(th)),sp(&format!("{}╮","─".repeat(tail)),th.gray,th.bg,dim_mod(th))])];
    let content_w=width.saturating_sub(6);
    for line in content{
        let w=line.width(); let pad=content_w.saturating_sub(w);
        let mut spans=vec![sp("│  ",th.gray,th.bg,dim_mod(th))];
        spans.extend(line.spans.into_iter());
        spans.push(sp(&format!("{}  │"," ".repeat(pad)),th.gray,th.bg,dim_mod(th)));
        out.push(Line::from(spans));
    }
    out.push(Line::from(sp(&format!("╰{}╯","─".repeat(inner)),th.gray,th.bg,dim_mod(th))));
    out
}
fn round_box_lines(th:&UiTheme,width:usize,focused:bool,left:Vec<Span<'static>>,right:Vec<Span<'static>>)->Vec<Line<'static>>{
    let bc=if focused{th.primary}else{th.gray};
    let bm=if !focused&&th.dim{Modifier::DIM}else{Modifier::empty()};
    let inner=width.saturating_sub(2);
    let content_w=width.saturating_sub(6);
    let lw:usize=left.iter().map(|s|s.content.chars().count()).sum();
    let rw:usize=right.iter().map(|s|s.content.chars().count()).sum();
    let pad=content_w.saturating_sub(lw+rw);
    let mut mid=vec![sp("│  ",bc,th.bg,bm)];
    mid.extend(left);
    mid.push(sp(&" ".repeat(pad),th.primary,th.bg,Modifier::empty()));
    mid.extend(right);
    mid.push(sp("  │",bc,th.bg,bm));
    vec![
        Line::from(sp(&format!("╭{}╮","─".repeat(inner)),bc,th.bg,bm)),
        Line::from(mid),
        Line::from(sp(&format!("╰{}╯","─".repeat(inner)),bc,th.bg,bm)),
    ]
}
fn choice_row(th:&UiTheme,selected:bool,tag:&str,desc:&str)->Line<'static>{
    let indicator=if selected{"❯ "}else{"  "};
    let raw=format!("[{}]",tag);
    let padded=format!("{:<12}",raw);
    let (tfg,tbg,tmods)=if selected{(th.bg,th.primary,Modifier::BOLD)}else{(th.primary,th.bg,Modifier::empty())};
    let (dfg,dmods)=if selected{(th.primary,Modifier::BOLD)}else{(th.gray,dim_mod(th))};
    Line::from(vec![
        sp(indicator,th.primary,th.bg,Modifier::BOLD),
        Span::styled(padded,Style::default().fg(tfg).bg(tbg).add_modifier(tmods)),
        sp("  ",th.gray,th.bg,dim_mod(th)),
        sp(desc,dfg,th.bg,dmods),
    ])
}
fn picking_options_for(platform:Platform)->Vec<(MediaTarget,&'static str,&'static str)>{
    let mut v=vec![(MediaTarget::Photos,"Photos","Feed images and carousels"),(MediaTarget::Videos,"Videos","Reels and timeline clips")];
    if platform==Platform::Instagram{
        v.push((MediaTarget::Stories,"Stories","Active 24h stories"));
        v.push((MediaTarget::Highlights,"Highlights","Saved story archive reels"));
    }
    v.push((MediaTarget::All,"Everything","Complete profile download"));
    v
}
fn choice_tag(c:MediaTarget)->&'static str{ match c{MediaTarget::Photos=>"PHOTOS",MediaTarget::Videos=>"VIDEOS",MediaTarget::Stories=>"STORIES",MediaTarget::Highlights=>"HIGHLIGHTS",MediaTarget::All=>"EVERYTHING"} }
fn shortcuts_spans(th:&UiTheme,items:&[(String,String)])->Vec<Span<'static>>{
    let mut spans=Vec::new();
    for (i,(k,l)) in items.iter().enumerate(){
        if i>0{ spans.push(sp("  ·  ",th.gray,th.bg,dim_mod(th))); }
        spans.push(sp(k,th.primary,th.bg,Modifier::empty()));
        spans.push(sp(&format!(" {}",l),th.gray,th.bg,dim_mod(th)));
    }
    spans
}
fn footer_items(view:&View,mode:&str)->Vec<(String,String)>{
    let base:Vec<(&str,&str)>=match view{
        View::Input=>vec![("↵","download"),("^w","watcher"),("^b","batch"),("^s","settings"),("^p","history"),("^c","quit")],
        View::Pull=>vec![("↑↓","navigate"),("space","toggle"),("a","all"),("d","untrack"),("c","clear all"),("↵","pull"),("esc","back"),("^c","quit")],
        View::Platform=>vec![("↑↓","choose"),("↵","select"),("esc","back"),("^c","quit")],
        View::Picking=>vec![("↑↓","choose"),("↵","download"),("esc","back"),("^c","quit")],
        View::Downloading=>vec![("esc","cancel"),("^c","quit")],
        View::Complete=>vec![("o","reveal"),("↵","download another"),("^c","quit")],
        View::Error=>vec![("↵","try again"),("^c","quit")],
        View::Settings=>vec![("tab","switch field"),("^s","save"),("esc","back"),("^c","quit")],
        View::Watcher=>vec![("c","target"),("m","sidecar"),("o","open dir"),("esc","back"),("^c","quit")],
        View::Batch=>vec![("tab","switch field"),("c","target"),("m","sidecar"),("l","limit"),("d","date"),("r","resume"),("↵","start"),("esc","back"),("^c","quit")],
    };
    let mut v:Vec<(String,String)>=base.into_iter().map(|(a,b)|(a.into(),b.into())).collect();
    v.push(("^t".into(),format!("theme:{}",mode))); v
}
fn tail_window(s:&str,max:usize)->String{
    let chars:Vec<char>=s.chars().collect();
    if chars.len()<=max{return s.to_string();}
    chars[chars.len()-max..].iter().collect()
}
fn compute_scanner(tick:usize,width:usize,block:usize)->(usize,usize){
    let max_pos=width.saturating_sub(block);
    if max_pos==0{return (0,width);}
    let cycle=2*max_pos;
    let phase=tick%cycle;
    let pos=if phase<=max_pos{phase}else{cycle-phase};
    (pos,block)
}
fn settings_cookie_ok(dir:&str)->bool{
    let detected=if dir.trim().is_empty(){crate::cookies::detect_available_cookies(None)}else{crate::cookies::detect_available_cookies(Some(dir))};
    !detected.is_empty()
}
fn settings_cookie_feedback(dir:&str)->String{
    if dir.trim().is_empty(){
        let d=crate::cookies::detect_available_cookies(None);
        if d.is_empty(){"default paths · no recognized cookies found".to_string()}else{format!("default paths · {} cookie(s) found ({})",d.len(),d.iter().map(|p|p.as_str()).collect::<Vec<_>>().join(", "))}
    } else {
        let expanded=crate::paths::expand_path(dir.trim());
        if !expanded.exists(){"directory does not exist yet".to_string()}
        else{
            let d=crate::cookies::detect_available_cookies(Some(dir));
            if d.is_empty(){"no recognized cookie files found in this directory".to_string()}else{format!("✓ {} cookie(s) found ({})",d.len(),d.iter().map(|p|p.as_str()).collect::<Vec<_>>().join(", "))}
        }
    }
}
fn settings_browser_feedback(pref:&str)->String{
    if pref=="auto"{
        match crate::cookies::detect_system_default_browser(){
            Some(b)=>format!("system default: {} (auto-extract session cookies)",b.name),
            None=>"system default: none detected (falls back to cookie files)".to_string(),
        }
    } else if pref=="none"||pref.is_empty(){
        "manual cookie files only".to_string()
    } else {
        let name=crate::cookies::list_detected_browsers().into_iter().find(|b|b.id==pref).map(|b|b.name).unwrap_or_else(||pref.to_string());
        format!("live session cookies from {}",name)
    }
}
fn settings_download_feedback(dir:&str)->String{
    if dir.trim().is_empty(){"default: platform Downloads / Open Nami".to_string()}else{format!("target: {}",crate::paths::absolutize(&crate::paths::expand_path(dir.trim())).display())}
}

fn compute_settings_report(cookies_dir:&str)->SettingsReport{
    let works=|bin:&str,flag:&str|{ if crate::engines::command_works(bin,&[flag]){return true;} let (cmd,base)=crate::engines::resolve_engine_command(bin); let mut args=base; args.push(flag.into()); let refs:Vec<&str>=args.iter().map(|s|s.as_str()).collect(); crate::engines::command_works(&cmd,&refs) };
    let (gdl,yt,ff)=std::thread::scope(|s|{
        let a=s.spawn(||works("gallery-dl","--version"));
        let b=s.spawn(||works("yt-dlp","--version"));
        let c=s.spawn(||crate::engines::command_works("ffmpeg",&["-version"]));
        (a.join().unwrap_or(false),b.join().unwrap_or(false),c.join().unwrap_or(false))
    });
    let mut storage_ok=false;
    { let d=dirs::home_dir().unwrap_or_default().join(".open-nami"); if std::fs::create_dir_all(&d).is_ok(){ let f=d.join(format!(".doctor_test_{}",std::process::id())); if std::fs::write(&f,"ok").is_ok(){ let _=std::fs::remove_file(&f); storage_ok=true; } } }
    let mut cookiesfound:Vec<String>=crate::cookies::detect_available_cookies(if cookies_dir.trim().is_empty(){None}else{Some(cookies_dir)}).iter().map(|x|x.as_str().to_string()).collect();
    let pref=crate::config::load_config().cookies_from_browser;
    if !pref.eq_ignore_ascii_case("none"){
        for plat in ["instagram","tiktok","facebook","x"]{
            if !cookiesfound.iter().any(|c|c==plat){
                let probe=std::env::temp_dir().join(format!("open-nami-set-{}-{}.txt",plat,std::process::id()));
                if crate::cookies::export_cookies_for_platform(&pref,plat,&probe){ if std::fs::metadata(&probe).map(|m|m.len()>20).unwrap_or(false){ cookiesfound.push(plat.to_string()); } }
                let _=std::fs::remove_file(&probe);
            }
        }
    }
    let runtime=std::process::Command::new("rustc").arg("--version").output().ok().map(|o|String::from_utf8_lossy(&o.stdout).trim().to_string()).filter(|s|!s.is_empty()).unwrap_or_else(||format!("open-nami v{} (Rust)",crate::VERSION));
    SettingsReport{gdl,yt,ff,storage_ok,cookies:cookiesfound,runtime}
}

fn draw(f:&mut Frame,app:&App){
    let th=ui_theme(&app.theme);
    let area=f.area();
    let area_w=area.width as usize;
    f.render_widget(Clear,area);
    f.render_widget(Block::default().style(Style::default().bg(th.bg)),area);
    let box_w=(area_w.saturating_sub(6)).clamp(14,64);
    let content_w=(area_w.saturating_sub(4)).clamp(10,78);
    let mut lines:Vec<Line>=Vec::new();
    let mut hits:Vec<(usize,usize,usize,u8,usize)>=Vec::new();
    let mut cursor_rel:Option<(usize,usize)>=None;
    for art in LOGO_ART{
        lines.push(centered_line(vec![sp(art,brand_color(),th.bg,Modifier::BOLD)],area_w,th.bg));
    }
    lines.push(blank_line(th.bg));
    lines.push(centered_line(vec![sp(TAGLINE,th.primary,th.bg,Modifier::empty())],area_w,th.bg));
    lines.push(centered_line(vec![sp("instagram · tiktok · facebook · x · +more",th.gray,th.bg,dim_mod(&th))],area_w,th.bg));
    lines.push(blank_line(th.bg));
    let header_len=lines.len();
    let view_start=lines.len();
    match app.view{
        View::Input=>{
            let avail=box_w.saturating_sub(6);
            let (ispans,iwidth)=if app.input.is_empty(){
                (vec![sp("https://instagram.com/profile or @profile…",th.gray,th.bg,dim_mod(&th))],"https://instagram.com/profile or @profile…".chars().count())
            } else {
                let vis=tail_window(&app.input,avail);
                let w=vis.chars().count();
                (vec![sp(&vis,th.primary,th.bg,Modifier::empty())],w)
            };
            let flines=framed_input_lines(&th,"Paste a profile link",box_w,Some("download"),ispans,iwidth);
            let total_fw=box_w+12;
            let bx=area_w.saturating_sub(total_fw)/2;
            let row0=lines.len()-view_start;
            cursor_rel=Some((header_len+row0+1,bx+4+iwidth));
            for l in flines{ lines.push(block_line(l.spans.into_iter().collect(),area_w,total_fw,th.bg)); }
            if app.input.is_empty() && app.clipboard_offer.is_some(){
                lines.push(centered_line(vec![sp("link in your clipboard: Tab to paste it",th.gray,th.bg,dim_mod(&th))],area_w,th.bg));
            }
            if app.tracked_count>0 && app.input.is_empty(){
                lines.push(blank_line(th.bg));
                lines.push(centered_line(vec![sp("[p]",th.primary,th.bg,Modifier::BOLD),sp(&format!(" Pull Updates ({} tracked)",app.tracked_count),th.gray,th.bg,dim_mod(&th))],area_w,th.bg));
            }
            if let Some(a)=&app.announcement{
                lines.push(blank_line(th.bg));
                let (tag,color)=match a.level.as_deref(){Some("warning")=>("UPDATE",Color::Yellow),Some("alert")=>("ALERT",Color::Yellow),_=>("INFO",Color::Cyan)};
                let mut spans=vec![sp(&format!("[{}] ",tag),color,th.bg,Modifier::BOLD),sp(&format!("{}: ",a.title),color,th.bg,Modifier::BOLD),sp(&a.message,color,th.bg,Modifier::empty())];
                if a.url.is_some(){ spans.push(sp(" ",color,th.bg,Modifier::empty())); spans.push(sp("[Details]",color,th.bg,Modifier::UNDERLINED)); }
                lines.push(centered_line(spans,area_w,th.bg));
            }
            lines.push(blank_line(th.bg));
            let mut vspans=vec![sp(&format!("v{}",app.version),brand_color(),th.bg,Modifier::UNDERLINED)];
            if let Some(lv)=&app.latest_version{ if lv!=&app.version{ vspans.push(sp(" · update: ",Color::Yellow,th.bg,Modifier::empty())); vspans.push(sp(&format!("v{}",lv),brand_color(),th.bg,Modifier::UNDERLINED)); } }
            vspans.push(sp(" · by ",th.gray,th.bg,dim_mod(&th)));
            vspans.push(sp("OpenSelena",brand_color(),th.bg,Modifier::UNDERLINED));
            lines.push(centered_line(vspans,area_w,th.bg));
        }
        View::Platform=>{
            let prof=app.profile.clone().unwrap_or(ParsedProfile{platform:Platform::Unknown,username:String::new(),clean_url:String::new(),raw_input:String::new()});
            let panel_w=38usize;
            let left_w=content_w.saturating_sub(panel_w);
            let bx=area_w.saturating_sub(content_w)/2;
            let mut prows:Vec<Line>=Vec::new();
            for (i,(name,sp_plat)) in PLATFORMS.iter().enumerate(){
                prows.push(choice_row(&th,i==app.platform_cursor,&sp_plat.as_str().to_uppercase(),name));
            }
            let plines=panel_lines(&th,"Platform",panel_w,prows);
            let left_texts:Vec<Vec<Span<'static>>>=vec![
                vec![],
                vec![sp(&format!("@{}",prof.username),th.primary,th.bg,Modifier::BOLD)],
                vec![],
                vec![sp("▸ Choose platform",th.gray,th.bg,dim_mod(&th))],
                vec![],
                vec![sp("Select target platform for this profile",th.gray,th.bg,dim_mod(&th))],
            ];
            for i in 0..plines.len(){
                let mut spans:Vec<Span<'static>>=vec![sp(&" ".repeat(bx),th.primary,th.bg,Modifier::empty())];
                let mut lspans=left_texts.get(i).cloned().unwrap_or_default();
                let cur_w:usize=lspans.iter().map(|s|s.content.chars().count()).sum();
                spans.append(&mut lspans);
                spans.push(sp(&" ".repeat(left_w.saturating_sub(cur_w)),th.primary,th.bg,Modifier::empty()));
                spans.extend(plines[i].spans.clone());
                lines.push(Line::from(spans));
                if i>=1&&i<=4{
                    hits.push((lines.len()-1-view_start,bx+left_w,bx+content_w,0,i-1));
                }
            }
        }
        View::Picking=>{
            if let Some(prof)=&app.profile{
                lines.push(centered_line(vec![sp(&format!("@{}",prof.username),th.primary,th.bg,Modifier::BOLD)],area_w,th.bg));
                lines.push(blank_line(th.bg));
                let pname=match prof.platform{Platform::Instagram=>"Instagram",Platform::Tiktok=>"TikTok",Platform::Facebook=>"Facebook",Platform::X=>"X",Platform::Unknown=>"Unknown"};
                let sub=format!("▸ {}{}",pname,if prof.clean_url.is_empty(){String::new()}else{format!(" · {}",prof.clean_url)});
                lines.push(centered_line(vec![sp(&crate::format::truncate(&sub,area_w.saturating_sub(4)),th.gray,th.bg,dim_mod(&th))],area_w,th.bg));
                lines.push(blank_line(th.bg));
                lines.push(centered_line(vec![sp("Select target media:",th.gray,th.bg,dim_mod(&th))],area_w,th.bg));
                lines.push(blank_line(th.bg));
                let bw=(content_w.saturating_sub(8)).clamp(44,48);
                let bx=area_w.saturating_sub(bw)/2;
                let items=picking_options_for(prof.platform);
                for (i,(choice,_label,desc)) in items.iter().enumerate(){
                    hits.push((lines.len()-view_start,bx,bx+bw,1,i));
                    lines.push(block_line(choice_row(&th,i==app.picking_cursor,choice_tag(*choice),desc).spans.into_iter().collect(),area_w,bw,th.bg));
                }
                if app.has_checkpoint{
                    lines.push(blank_line(th.bg));
                    lines.push(block_line(vec![sp("⚡ Checkpoint found (cursor saved)",th.primary,th.bg,Modifier::BOLD)],area_w,bw,th.bg));
                }
            }
        }
        View::Downloading=>{
            let uname=app.profile.as_ref().map(|p|p.username.clone()).unwrap_or_default();
            let job=if !app.dl_job.is_empty(){app.dl_job.clone()}else{app.dl_choice_label.clone()};
            lines.push(centered_line(vec![sp(&format!("@{} · {}",uname,job),th.gray,th.bg,dim_mod(&th))],area_w,th.bg));
            lines.push(blank_line(th.bg));
            let elapsed_ms=app.dl_started.map(|t|t.elapsed().as_millis() as u64).unwrap_or(0);
            let tick=(elapsed_ms/75) as usize;
            let (before,active)=compute_scanner(tick,30,6);
            lines.push(centered_line(vec![
                sp(&"░".repeat(before),th.gray,th.bg,dim_mod(&th)),
                sp(&"█".repeat(active),th.primary,th.bg,Modifier::empty()),
                sp(&"░".repeat(30-before-active),th.gray,th.bg,dim_mod(&th)),
            ],area_w,th.bg));
            lines.push(blank_line(th.bg));
            let frames=["⠋","⠙","⠹","⠸","⠼","⠴","⠦","⠧"];
            let frame=frames[((elapsed_ms/80) as usize)%frames.len()];
            let status=crate::format::truncate(&app.dl_status,60);
            lines.push(centered_line(vec![sp(frame,th.primary,th.bg,Modifier::empty()),sp(&format!(" {}",status),th.gray,th.bg,dim_mod(&th))],area_w,th.bg));
            lines.push(blank_line(th.bg));
            lines.push(centered_line(vec![sp(&format!("{} downloaded  ·  {} archived  ·  {} elapsed",app.dl_downloaded,app.dl_skipped,crate::format::format_duration((elapsed_ms/1000) as f64)),th.gray,th.bg,dim_mod(&th))],area_w,th.bg));
            let mut badges:Vec<String>=Vec::new();
            if app.write_metadata{badges.push("Sidecars: ON".into());}
            if let Some(l)=app.limit{badges.push(format!("Limit: {}",l));}
            if let Some(s)=&app.since{badges.push(format!("Date: {}",s));}
            if !badges.is_empty(){
                lines.push(centered_line(vec![sp(&badges.join(" · "),th.gray,th.bg,dim_mod(&th))],area_w,th.bg));
            }
            if let Some(od)=&app.dl_output_dir{
                let home=dirs::home_dir().map(|h|h.to_string_lossy().to_string()).unwrap_or_default();
                lines.push(centered_line(vec![sp(&format!("saving to {}",crate::format::shorten_path(&od.to_string_lossy(),&home,54)),th.gray,th.bg,dim_mod(&th))],area_w,th.bg));
            }
        }
        View::Complete=>{
            let (mut is_zero,mut dl,mut sk,mut outdir)=(true,0usize,0usize,String::new());
            if let Some(r)=&app.result{ is_zero=r.downloaded_count==0&&r.skipped_count==0; dl=r.downloaded_count; sk=r.skipped_count; outdir=r.output_dir.to_string_lossy().to_string(); }
            let home=dirs::home_dir().map(|h|h.to_string_lossy().to_string()).unwrap_or_default();
            if is_zero{
                lines.push(centered_line(vec![sp("✓ profile scanned ",th.primary,th.bg,Modifier::BOLD),sp(": 0 media items found",th.primary,th.bg,Modifier::empty())],area_w,th.bg));
                lines.push(centered_line(vec![sp(&crate::format::shorten_path(&outdir,&home,60),th.gray,th.bg,dim_mod(&th))],area_w,th.bg));
                lines.push(centered_line(vec![sp("no photos or videos available",th.gray,th.bg,dim_mod(&th))],area_w,th.bg));
            } else {
                lines.push(centered_line(vec![sp("✓ profile downloaded! ",th.primary,th.bg,Modifier::BOLD),sp("saved to:",th.primary,th.bg,Modifier::empty())],area_w,th.bg));
                lines.push(centered_line(vec![sp(&crate::format::shorten_path(&outdir,&home,60),th.gray,th.bg,dim_mod(&th))],area_w,th.bg));
                let plural=if dl==1{""}else{"s"};
                let skip_text=if sk>0{format!(" ({} archived)",sk)}else{String::new()};
                lines.push(centered_line(vec![sp(&format!("{} media item{} downloaded{}",dl,plural,skip_text),th.gray,th.bg,dim_mod(&th))],area_w,th.bg));
                lines.push(centered_line(vec![sp("✓ indexed in media ledger",th.gray,th.bg,dim_mod(&th))],area_w,th.bg));
            }
            lines.push(blank_line(th.bg));
            hits.push((lines.len()-view_start,area_w/2-10,area_w/2+12,6,0));
            lines.push(centered_line(vec![sp("[o]",th.primary,th.bg,Modifier::BOLD),sp(" reveal in folder",th.gray,th.bg,dim_mod(&th))],area_w,th.bg));
            lines.push(blank_line(th.bg));
            let label="↵ download another";
            let bw=label.chars().count()+8;
            let bx=area_w.saturating_sub(bw)/2;
            lines.push(block_line(vec![sp(&format!("╭{}╮","─".repeat(bw-2)),th.gray,th.bg,dim_mod(&th))],area_w,bw,th.bg));
            hits.push((lines.len()-view_start,bx,bx+bw,6,1));
            lines.push(block_line(vec![sp("│   ",th.gray,th.bg,dim_mod(&th)),sp(label,th.primary,th.bg,Modifier::BOLD),sp("   │",th.gray,th.bg,dim_mod(&th))],area_w,bw,th.bg));
            lines.push(block_line(vec![sp(&format!("╰{}╯","─".repeat(bw-2)),th.gray,th.bg,dim_mod(&th))],area_w,bw,th.bg));
            if let Some(r)=&app.result{
                if !r.errors.is_empty(){
                    lines.push(blank_line(th.bg));
                    for e in r.errors.iter().take(3){
                        lines.push(centered_line(vec![sp(&crate::format::truncate(&format!("• {}",crate::format::clean_inline_error(e)),76),Color::Red,th.bg,dim_mod(&th))],area_w,th.bg));
                    }
                }
            }
        }
        View::Error=>{
            let classified=crate::format::classify_engine_error(&app.error_msg);
            lines.push(centered_line(vec![sp(&format!("✗ {}",classified.message),th.primary,th.bg,Modifier::BOLD)],area_w,th.bg));
            lines.push(blank_line(th.bg));
            lines.push(centered_line(vec![sp(&format!("Hint: {}",classified.hint),th.gray,th.bg,dim_mod(&th))],area_w,th.bg));
        }
        View::Pull=>{
            let mut content:Vec<Line>=vec![blank_line(th.bg)];
            if app.pull_profiles.is_empty(){
                content.push(Line::from(sp("No tracked profiles found.",th.gray,th.bg,dim_mod(&th))));
                content.push(Line::from(sp("Download profiles with open-nami <url> to start tracking updates.",th.gray,th.bg,dim_mod(&th))));
                content.push(blank_line(th.bg));
                content.push(Line::from(sp("[Esc] Back",th.primary,th.bg,Modifier::empty())));
            } else {
                let max_rows=14usize;
                let start=if app.pull_profiles.len()<=max_rows{0}else{app.pull_cursor.saturating_sub(max_rows/2).min(app.pull_profiles.len()-max_rows)};
                let end=(start+max_rows).min(app.pull_profiles.len());
                for idx in start..end{
                    let p=&app.pull_profiles[idx];
                    let is_cur=idx==app.pull_cursor;
                    let sel=app.pull_selected.contains(&idx);
                    let meta=format!("{} · {} items · {}",p.choice,p.media_count,crate::format::truncate(&p.last_pulled_at.replace('T'," "),16));
                    let left=format!("{} @{}",p.platform,p.username);
                    let inner_w=content_w.saturating_sub(6);
                    let lead_w=2+4;
                    let pad=inner_w.saturating_sub(lead_w+left.chars().count()+meta.chars().count());
                    content.push(Line::from(vec![
                        sp(if is_cur{"❯ "}else{"  "},th.primary,th.bg,Modifier::BOLD),
                        sp(if sel{"[x]"}else{"[ ]"},if sel{Color::Green}else{th.gray},th.bg,Modifier::empty()),
                        sp(" ",th.primary,th.bg,Modifier::empty()),
                        sp(&left,if is_cur{th.primary}else{th.gray},th.bg,if is_cur{Modifier::BOLD}else{Modifier::empty()}),
                        sp(&" ".repeat(pad),th.gray,th.bg,Modifier::empty()),
                        sp(&meta,th.gray,th.bg,dim_mod(&th)),
                    ]));
                }
            }
            if !app.pull_lines.is_empty(){
                content.push(blank_line(th.bg));
                for l in app.pull_lines.iter().rev().take(5).rev(){
                    let (c,m)=if l.starts_with('✓'){(th.primary,Modifier::empty())}else if l.starts_with('✗'){(Color::Red,Modifier::empty())}else{(th.gray,dim_mod(&th))};
                    content.push(Line::from(sp(l,c,th.bg,m)));
                }
            }
            content.push(blank_line(th.bg));
            let panel=panel_lines(&th,&format!("Tracked Profiles ({})",app.pull_profiles.len()),content_w,content);
            let bx=area_w.saturating_sub(content_w)/2;
            if !app.pull_profiles.is_empty(){
                let max_rows=14usize;
                let start=if app.pull_profiles.len()<=max_rows{0}else{app.pull_cursor.saturating_sub(max_rows/2).min(app.pull_profiles.len()-max_rows)};
                let end=(start+max_rows).min(app.pull_profiles.len());
                for (k,idx) in (start..end).enumerate(){
                    hits.push((lines.len()-view_start+2+k,bx,bx+content_w,2,idx));
                }
            }
            for l in panel{ lines.push(block_line(l.spans.into_iter().collect(),area_w,content_w,th.bg)); }
        }
        View::Settings=>{
            let bx=area_w.saturating_sub(box_w)/2;
            let focused=app.set_cursor;
            let (ispans,iwidth)=if app.set_cookies_dir.is_empty(){(vec![sp("e.g. F:\\Nami\\cookies or ./cookies",th.gray,th.bg,dim_mod(&th))],"e.g. F:\\Nami\\cookies or ./cookies".chars().count())}else{let v=tail_window(&app.set_cookies_dir,box_w.saturating_sub(6));let w=v.chars().count();(vec![sp(&v,th.primary,th.bg,Modifier::empty())],w)};
            let ftitle=if focused==0{"● Cookies Folder"}else{"○ Cookies Folder"};
            if focused==0{ cursor_rel=Some((lines.len()-view_start+1,bx+4+iwidth)); }
            hits.push((lines.len()-view_start+1,bx,bx+box_w,3,0));
            for l in framed_input_lines(&th,ftitle,box_w,None,ispans,iwidth){ lines.push(block_line(l.spans.into_iter().collect(),area_w,box_w,th.bg)); }
            lines.push(centered_line(vec![sp(&settings_cookie_feedback(&app.set_cookies_dir),if settings_cookie_ok(&app.set_cookies_dir){th.primary}else{th.gray},th.bg,if settings_cookie_ok(&app.set_cookies_dir){Modifier::empty()}else{dim_mod(&th)})],area_w,th.bg));
            lines.push(blank_line(th.bg));
            hits.push((lines.len()-view_start+1,bx,bx+box_w,3,1));
            for l in round_box_lines(&th,box_w,focused==1,
                vec![sp(if focused==1{"● Browser Cookie Bridge"}else{"○ Browser Cookie Bridge"},if focused==1{th.primary}else{th.gray},th.bg,if focused==1{Modifier::BOLD}else{Modifier::empty()})],
                vec![sp(&format!("[{}]",app.set_browser.to_uppercase()),if app.set_browser!="none"{th.primary}else{th.gray},th.bg,Modifier::BOLD)]){ lines.push(block_line(l.spans.into_iter().collect(),area_w,box_w,th.bg)); }
            lines.push(centered_line(vec![sp(&settings_browser_feedback(&app.set_browser),th.gray,th.bg,dim_mod(&th))],area_w,th.bg));
            lines.push(blank_line(th.bg));
            let (ispans2,iwidth2)=if app.set_download_dir.is_empty(){(vec![sp("e.g. D:\\Downloads\\Open Nami",th.gray,th.bg,dim_mod(&th))],"e.g. D:\\Downloads\\Open Nami".chars().count())}else{let v=tail_window(&app.set_download_dir,box_w.saturating_sub(6));let w=v.chars().count();(vec![sp(&v,th.primary,th.bg,Modifier::empty())],w)};
            let dtitle=if focused==2{"● Download Directory"}else{"○ Download Directory"};
            if focused==2{ cursor_rel=Some((lines.len()-view_start+1,bx+4+iwidth2)); }
            hits.push((lines.len()-view_start+1,bx,bx+box_w,3,2));
            for l in framed_input_lines(&th,dtitle,box_w,None,ispans2,iwidth2){ lines.push(block_line(l.spans.into_iter().collect(),area_w,box_w,th.bg)); }
            lines.push(centered_line(vec![sp(&settings_download_feedback(&app.set_download_dir),th.gray,th.bg,dim_mod(&th))],area_w,th.bg));
            lines.push(blank_line(th.bg));
            hits.push((lines.len()-view_start+1,bx,bx+box_w,3,3));
            for l in round_box_lines(&th,box_w,focused==3,
                vec![sp(if focused==3{"● Write Captions & Metadata Sidecars (.json)"}else{"○ Write Captions & Metadata Sidecars (.json)"},if focused==3{th.primary}else{th.gray},th.bg,if focused==3{Modifier::BOLD}else{Modifier::empty()})],
                vec![sp(if app.set_write_meta{"[ENABLED]"}else{"[DISABLED]"},if app.set_write_meta{th.primary}else{th.gray},th.bg,Modifier::BOLD)]){ lines.push(block_line(l.spans.into_iter().collect(),area_w,box_w,th.bg)); }
            lines.push(blank_line(th.bg));
            hits.push((lines.len()-view_start+1,bx,bx+box_w,3,4));
            for l in round_box_lines(&th,box_w,focused==4,
                vec![sp(if focused==4{"● Default Post Limit"}else{"○ Default Post Limit"},if focused==4{th.primary}else{th.gray},th.bg,if focused==4{Modifier::BOLD}else{Modifier::empty()})],
                vec![sp(&match app.set_limit{Some(n)=>format!("[{} posts]",n),None=>"[ALL]".to_string()},th.primary,th.bg,Modifier::BOLD)]){ lines.push(block_line(l.spans.into_iter().collect(),area_w,box_w,th.bg)); }
            lines.push(blank_line(th.bg));
            if let Some(rep)=&app.settings_report{
                let bc=th.gray; let bm=dim_mod(&th);
                let innerw=box_w.saturating_sub(2);
                let contentw=box_w.saturating_sub(6);
                lines.push(block_line(vec![sp(&format!("╭{}╮","─".repeat(innerw)),bc,th.bg,bm)],area_w,box_w,th.bg));
                let left="System Diagnostics"; let right=&rep.runtime;
                let pad=contentw.saturating_sub(left.len()+right.len());
                lines.push(block_line(vec![sp("│  ",bc,th.bg,bm),sp(left,th.primary,th.bg,Modifier::BOLD),sp(&" ".repeat(pad),th.primary,th.bg,Modifier::empty()),sp(right,th.gray,th.bg,dim_mod(&th)),sp("  │",bc,th.bg,bm)],area_w,box_w,th.bg));
                let eng=|ok:bool,name:&str|{ (if ok{Color::Green}else{Color::Red},format!("{} {}",if ok{"✓"}else{"✗"},name)) };
                let (c1,t1)=eng(rep.gdl,"gallery-dl"); let (c2,t2)=eng(rep.yt,"yt-dlp"); let (c3,t3)=eng(rep.ff,"ffmpeg");
                lines.push(block_line(vec![sp("│  ",bc,th.bg,bm),sp("Engines: ",th.gray,th.bg,dim_mod(&th)),sp(&t1,c1,th.bg,Modifier::empty()),sp(" · ",th.gray,th.bg,dim_mod(&th)),sp(&t2,c2,th.bg,Modifier::empty()),sp(" · ",th.gray,th.bg,dim_mod(&th)),sp(&t3,c3,th.bg,Modifier::empty()),sp("  │",bc,th.bg,bm)],area_w,box_w,th.bg));
                let stor=if rep.storage_ok{("✓ SQLite ready",Color::Green)}else{("✗ SQLite unavailable",Color::Red)};
                let cooktext=if rep.cookies.is_empty(){"none detected".to_string()}else{format!("✓ {} ({})",rep.cookies.len(),rep.cookies.join(", "))};
                let leftpart=format!("Storage: {}",stor.0);
                let rightpart=format!("Cookies: {}",cooktext);
                let pad2=contentw.saturating_sub(leftpart.chars().count()+rightpart.chars().count());
                lines.push(block_line(vec![sp("│  ",bc,th.bg,bm),sp("Storage: ",th.gray,th.bg,dim_mod(&th)),sp(stor.0,stor.1,th.bg,Modifier::empty()),sp(&" ".repeat(pad2+2),th.primary,th.bg,Modifier::empty()),sp("Cookies: ",th.gray,th.bg,dim_mod(&th)),sp(&cooktext,if rep.cookies.is_empty(){th.gray}else{th.primary},th.bg,Modifier::empty()),sp("  │",bc,th.bg,bm)],area_w,box_w,th.bg));
                if let Some(lv)=&app.latest_version{
                    lines.push(block_line(vec![sp("│  ",bc,th.bg,bm),sp(&format!("★ update available: v{}",lv),Color::Yellow,th.bg,Modifier::empty()),sp("  │",bc,th.bg,bm)],area_w,box_w,th.bg));
                }
                lines.push(block_line(vec![sp(&format!("╰{}╯","─".repeat(innerw)),bc,th.bg,bm)],area_w,box_w,th.bg));
            }
        }
        View::Watcher=>{
            let pw=(area_w.saturating_sub(4)).min(72);
            let contentw=pw.saturating_sub(6);
            let mut content:Vec<Line>=vec![blank_line(th.bg)];
            let hdr_l="Watching clipboard…"; let hdr_r="auto-download on";
            let pad=contentw.saturating_sub(hdr_l.len()+hdr_r.len());
            content.push(Line::from(vec![sp(hdr_l,th.primary,th.bg,Modifier::BOLD),sp(&" ".repeat(pad),th.primary,th.bg,Modifier::empty()),sp(hdr_r,th.gray,th.bg,dim_mod(&th))]));
            content.push(Line::from(sp("Copy any Instagram, TikTok, Facebook or X profile link.",th.gray,th.bg,dim_mod(&th))));
            if let Some(od)=&app.output_dir{
                content.push(Line::from(sp(&format!("Output: {}",od),th.gray,th.bg,dim_mod(&th))));
            }
            if !app.watch_lines.is_empty(){
                content.push(blank_line(th.bg));
                content.push(Line::from(sp("Detected",th.primary,th.bg,Modifier::BOLD)));
                for l in app.watch_lines.iter().rev().take(6).rev(){
                    let (c,m)=if l.starts_with('✓')||l.starts_with("Finished"){(th.primary,Modifier::empty())}else if l.starts_with('✗'){(Color::Red,Modifier::empty())}else{(th.gray,dim_mod(&th))};
                    content.push(Line::from(sp(&crate::format::truncate(l,contentw),c,th.bg,m)));
                }
            }
            content.push(blank_line(th.bg));
            let target_owned=match WATCH_CHOICES[app.watch_choice_idx]{MediaTarget::All=>"EVERYTHING".to_string(),c=>c.as_str().to_uppercase()};
            let tpart_len=13+target_owned.len();
            let mpart_len=13+3;
            let opart_len=12;
            let total=tpart_len+mpart_len+opart_len;
            let gap1=(contentw.saturating_sub(total))/2; let gap2=contentw.saturating_sub(total+gap1);
            content.push(Line::from(vec![
                sp("[c] Target: ",th.gray,th.bg,Modifier::empty()),sp(&target_owned,th.primary,th.bg,Modifier::BOLD),sp(&" ".repeat(gap1),th.primary,th.bg,Modifier::empty()),
                sp("[m] Sidecars: ",th.gray,th.bg,Modifier::empty()),sp(if app.watch_meta{"ON"}else{"OFF"},th.primary,th.bg,Modifier::BOLD),sp(&" ".repeat(gap2),th.primary,th.bg,Modifier::empty()),
                sp("[o] Open dir",th.gray,th.bg,Modifier::empty()),
            ]));
            content.push(blank_line(th.bg));
            let panel=panel_lines(&th,"Clipboard Watcher Radar",pw,content);
            let bx=area_w.saturating_sub(pw)/2;
            let brow_rel=lines.len()-view_start+panel.len()-3;
            hits.push((brow_rel,bx,bx+pw/3,5,0));
            hits.push((brow_rel,bx+pw/3,bx+2*pw/3,5,1));
            hits.push((brow_rel,bx+2*pw/3,bx+pw,5,2));
            for l in panel{ lines.push(block_line(l.spans.into_iter().collect(),area_w,pw,th.bg)); }
        }
        View::Batch=>{
            let pw=(area_w.saturating_sub(4)).min(76);
            let contentw=pw.saturating_sub(6);
            let bx=area_w.saturating_sub(pw)/2;
            let mut content:Vec<Line>=vec![blank_line(th.bg)];
            let is_file=std::path::Path::new(app.batch_input.trim()).exists();
            content.push(Line::from(vec![
                sp(if is_file{"[ File (.txt) ]"}else{"[ Links / Handles ]"},if is_file{th.gray}else{th.primary},th.bg,Modifier::BOLD),
                sp("  ",th.gray,th.bg,Modifier::empty()),
                sp(if is_file{"[ Links / Handles ]"}else{"[ File (.txt) ]"},if is_file{th.primary}else{th.gray},th.bg,Modifier::BOLD),
            ]));
            content.push(blank_line(th.bg));
            let (ispans,iwidth)=if app.batch_input.is_empty(){(vec![sp("profiles.txt · or paste links (Ctrl+V)",th.gray,th.bg,dim_mod(&th))],"profiles.txt · or paste links (Ctrl+V)".chars().count())}else{let v=tail_window(&app.batch_input,contentw.saturating_sub(6));let w=v.chars().count();(vec![sp(&v,th.primary,th.bg,Modifier::empty())],w)};
            let ftitle=if is_file{"Batch file (.txt)"}else{"Links or @handles"};
            let framed=framed_input_lines(&th,ftitle,contentw,None,ispans,iwidth);
            let framed_start_rel=lines.len()-view_start+content.len();
            hits.push((framed_start_rel+1,bx+2,bx+pw-2,4,7));
            for l in framed{ content.push(l); }
            content.push(blank_line(th.bg));
            let date_label=DATE_PRESETS[app.batch_date_idx].unwrap_or("all");
            let limit_label=LIMIT_PRESETS[app.batch_limit_idx].map(|n|n.to_string()).unwrap_or_else(||"all".into());
            let plat_label=["INSTAGRAM","TIKTOK","FACEBOOK","X"][app.batch_platform_idx];
            let media_owned=match WATCH_CHOICES[app.batch_choice_idx]{MediaTarget::All=>"EVERYTHING".to_string(),c=>c.as_str().to_uppercase()};
            let opts:[(&str,String);6]=[
                ("[p] Platform: ",plat_label.to_string()),
                ("[c] Media: ",media_owned.clone()),
                ("[l] Posts: ",limit_label.to_string()),
                ("[d] Date: ",date_label.to_string()),
                ("[m] Sidecars: ",if app.batch_meta{"ON".into()}else{"OFF".into()}),
                ("[r] Resume: ",if app.batch_resume{"ON".into()}else{"OFF".into()}),
            ];
            let colw=contentw/2;
            for row in 0..3{
                let li=row*2; let ri=row*2+1;
                let mk=|idx:usize|->Vec<Span<'static>>{
                    let foc=app.batch_focus_options&&app.batch_opt_cursor==idx;
                    vec![sp(opts[idx].0,if foc{th.primary}else{th.gray},th.bg,if foc{Modifier::BOLD}else{Modifier::empty()}),sp(&opts[idx].1,th.primary,th.bg,Modifier::BOLD)]
                };
                let mut spans=mk(li);
                let lw:usize=spans.iter().map(|s|s.content.chars().count()).sum();
                spans.push(sp(&" ".repeat(colw.saturating_sub(lw)+2),th.gray,th.bg,Modifier::empty()));
                spans.extend(mk(ri));
                hits.push((lines.len()-view_start+content.len(),bx+2,bx+2+colw,4,li));
                hits.push((lines.len()-view_start+content.len(),bx+2+colw,bx+pw-2,4,ri));
                content.push(Line::from(spans));
            }
            content.push(blank_line(th.bg));
            hits.push((lines.len()-view_start+content.len(),bx+pw/4,bx+3*pw/4,4,6));
            content.push(centered_line(vec![sp("↵ Start Batch Queue",th.primary,th.bg,Modifier::BOLD)],contentw,th.bg));
            if !app.batch_lines.is_empty(){
                content.push(blank_line(th.bg));
                for l in app.batch_lines.iter().rev().take(6).rev(){
                    let (c,m)=if l.starts_with('✓'){(th.primary,Modifier::empty())}else if l.starts_with('✗'){(Color::Red,Modifier::empty())}else{(th.gray,dim_mod(&th))};
                    content.push(Line::from(sp(&crate::format::truncate(l,contentw),c,th.bg,m)));
                }
            }
            content.push(blank_line(th.bg));
            let panel=panel_lines(&th,"Batch Queue",pw,content);
            for l in panel{ lines.push(block_line(l.spans.into_iter().collect(),area_w,pw,th.bg)); }
        }
    }
    lines.push(blank_line(th.bg));
    lines.push(blank_line(th.bg));
    let items=footer_items(&app.view,&app.theme);
    lines.push(centered_line(shortcuts_spans(&th,&items),area_w,th.bg));
    let total=lines.len();
    let top_pad=(area.height as usize).saturating_sub(total)/2;
    let mut all_lines:Vec<Line>=vec![blank_line(th.bg);top_pad];
    all_lines.extend(lines);
    let para=Paragraph::new(all_lines).style(Style::default().bg(th.bg));
    f.render_widget(para,area);
    if let Some((rel_row,col))=cursor_rel{
        let y=top_pad+rel_row;
        if y<(area.height as usize) && col<(area.width as usize){
            f.set_cursor_position((col as u16,y as u16));
        }
    }
    {
        let mut stored=app.hits.borrow_mut();
        stored.clear();
        for (rel,x0,x1,kind,idx) in hits{
            stored.push(MouseHit{y:(top_pad+rel) as u16,x0:x0 as u16,x1:x1 as u16,kind,idx});
        }
    }
}
#[cfg(test)]
mod render_tests {
    use super::*;
    fn render_text(app:&App)->(String,ratatui::buffer::Buffer){
        let backend = ratatui::backend::TestBackend::new(100, 30);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|f| draw(f, app)).unwrap();
        let buf = terminal.backend().buffer().clone();
        let mut text = String::new();
        for y in 0..30u16 { for x in 0..100u16 { text.push_str(buf[(x,y)].symbol()); } text.push('\n'); }
        (text,buf)
    }
    fn dark_app()->App{
        App::new(InitialOptions{input:None,choice:None,theme:"dark".into(),output_dir:None,since:None,until:None,limit:None,resume:false,write_metadata:None,version:"1.9.8".into()})
    }
    #[test]
    fn input_screen_matches_ts_layout() {
        let app=dark_app();
        let (text,buf)=render_text(&app);
        assert!(text.contains("█▀█ █▀█ █▀▀ █▀▄█"), "logo line1 missing:\n{}", text);
        assert!(text.contains("█ ▓ █▀▓"), "logo line2 missing");
        assert!(text.contains("▀▀▀ ▀   ▀▀▀"), "logo line3 missing");
        assert!(text.contains("grab any profile. paste. download. done."), "tagline missing");
        assert!(text.contains("instagram · tiktok · facebook · x · +more"), "platforms line missing");
        assert!(text.contains("Paste a profile link"), "framed title missing");
        assert!(text.contains("download"), "button missing");
        assert!(text.contains("https://instagram.com/profile or @profile…"), "placeholder missing");
        assert!(text.contains("theme:dark"), "footer theme missing");
        assert_eq!(buf[(2,2)].bg, Color::Rgb(24,24,27), "frame must be opaque dark");
        assert_eq!(buf[(50,15)].bg, Color::Rgb(24,24,27), "interior must be opaque dark");
    }
    #[test]
    fn picking_screen_shows_badges() {
        let mut app=dark_app();
        app.profile=Some(build_canonical_profile(SupportedPlatform::Instagram,"natgeo",Some("https://www.instagram.com/natgeo/")));
        app.view=View::Picking;
        let (text,_buf)=render_text(&app);
        assert!(text.contains("@natgeo"), "username header missing:\n{}", text);
        assert!(text.contains("[PHOTOS]"), "photos badge missing");
        assert!(text.contains("[EVERYTHING]"), "everything badge missing");
        assert!(text.contains("Select target media:"), "prompt missing");
    }
}
