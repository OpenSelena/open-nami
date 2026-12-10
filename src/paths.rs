use std::path::{Path, PathBuf};
use crate::config::load_config;

pub fn expand_path(dir:&str)->PathBuf{
    let home=dirs::home_dir().unwrap_or_default();
    if dir=="~" {return home;}
    if let Some(rest)=dir.strip_prefix("~/").or_else(||dir.strip_prefix("~\\")){ return home.join(rest); }
    PathBuf::from(dir)
}
pub fn resolve_platform_downloads_dir()->PathBuf{
    #[cfg(target_os="windows")]
    { if let Some(p)=resolve_windows_downloads(){ if is_accessible(&p){return p;} } }
    #[cfg(target_os="linux")]
    { if let Some(p)=resolve_linux_downloads(){ if is_accessible(&p){return p;} } }
    // linux also via runtime helper below (cfg guard duplicates avoided by cfg blocks above being exclusive on linux target)
    #[cfg(all(target_os="linux", not(target_os="linux")))]
    { let _=(); }
    dirs::home_dir().unwrap_or_default().join("Downloads")
}
#[cfg(target_os="linux")]
pub fn resolve_linux_downloads()->Option<PathBuf>{
    let home=dirs::home_dir()?;
    let cfg_home=std::env::var("XDG_CONFIG_HOME").ok().filter(|s|!s.is_empty()).map(PathBuf::from).unwrap_or_else(||home.join(".config"));
    let content=std::fs::read_to_string(cfg_home.join("user-dirs.dirs")).ok()?;
    for line in content.lines(){ let t=line.trim(); if t.starts_with('#'){continue;} if let Some(v)=t.strip_prefix("XDG_DOWNLOAD_DIR="){ let v=v.trim().trim_matches(|c|c=='"'||c=='\''); let exp=v.replace("$HOME",&home.to_string_lossy()).replace("${HOME}",&home.to_string_lossy()); return Some(PathBuf::from(exp)); } }
    None
}
#[cfg(target_os="windows")]
pub fn resolve_windows_downloads()->Option<PathBuf>{
    let out=std::process::Command::new("reg").args(["query",r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders","/v","{374DE290-123F-4565-9164-39C4925E467B}"]).output().ok()?;
    let text=String::from_utf8_lossy(&out.stdout);
    for line in text.lines(){ if line.to_lowercase().contains("{374de290-123f-4565-9164-39c4925e467b}"){ let parts:Vec<&str>=line.split_whitespace().collect(); if let Some(last)=parts.last(){ let home=dirs::home_dir().unwrap_or_default(); let exp=last.replace("%USERPROFILE%",&home.to_string_lossy()); return Some(PathBuf::from(exp)); } } }
    None
}
pub fn is_accessible(p:&Path)->bool{
    if p.exists(){return true;}
    let mut cur=p.parent();
    while let Some(c)=cur{ if c.exists(){return true;} cur=c.parent(); }
    Path::new("/").exists()
}
pub fn parse_linux_user_dirs(content:&str)->Option<String>{
    for line in content.lines(){ let t=line.trim(); if t.starts_with('#'){continue;} if let Some(v)=t.strip_prefix("XDG_DOWNLOAD_DIR="){ return Some(v.trim().trim_matches(|c|c=='"'||c=='\'').to_string()); } } None
}
pub fn resolve_download_base_dir(custom:Option<&str>)->PathBuf{
    if let Some(c)=custom{ if !c.trim().is_empty(){ return absolutize(&expand_path(c.trim())); } }
    if let Ok(v)=std::env::var("OPEN_NAMI_DIR").or_else(|_|std::env::var("NAMI_DIR")){ if !v.trim().is_empty(){ return absolutize(&expand_path(v.trim())); } }
    let cfg=load_config(); if let Some(d)=cfg.download_dir{ if !d.trim().is_empty(){ return absolutize(&expand_path(d.trim())); } }
    if let Ok(v)=std::env::var("NAMI_BASE_DIR"){ if !v.trim().is_empty(){ let p=expand_path(v.trim()); let p=if p.ends_with("downloads"){p}else{p.join("downloads")}; return absolutize(&p); } }
    resolve_platform_downloads_dir().join("Open Nami")
}
pub fn absolutize(p:&Path)->PathBuf{ if p.is_absolute(){p.to_path_buf()}else{std::env::current_dir().unwrap_or_default().join(p)} }
pub fn resolve_default_download_dir(platform:&str, username:&str, base:Option<&str>)->PathBuf{ resolve_download_base_dir(base).join(platform).join(username) }
pub fn get_open_nami_dir()->PathBuf{ dirs::home_dir().unwrap_or_default().join(".open-nami") }
pub fn get_bin_dir()->PathBuf{
    if let Ok(v)=std::env::var("OPEN_NAMI_BIN_DIR"){ if !v.trim().is_empty(){ return absolutize(&PathBuf::from(v.trim())); } }
    let base=std::env::var("OPEN_NAMI_DIR").ok().filter(|s|!s.trim().is_empty()).map(PathBuf::from).unwrap_or_else(||dirs::home_dir().unwrap_or_default());
    base.join(".open-nami").join("bin")
}
pub fn get_db_path()->PathBuf{
    if let Ok(v)=std::env::var("OPEN_NAMI_DB"){ let t=v.trim(); if !t.is_empty(){ if t==":memory:"{return PathBuf::from(t);} return absolutize(&expand_path(t)); } }
    get_open_nami_dir().join("nami.db")
}