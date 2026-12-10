use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AppConfig {
    #[serde(skip_serializing_if="Option::is_none")] pub theme: Option<String>,
    #[serde(rename="cookiesDir", skip_serializing_if="Option::is_none")] pub cookies_dir: Option<String>,
    #[serde(rename="cookiesFromBrowser", default="default_browser")] pub cookies_from_browser: String,
    #[serde(rename="downloadDir", skip_serializing_if="Option::is_none")] pub download_dir: Option<String>,
    #[serde(rename="writeMetadata", skip_serializing_if="Option::is_none")] pub write_metadata: Option<bool>,
    #[serde(rename="defaultLimit", skip_serializing_if="Option::is_none")] pub default_limit: Option<u64>,
}
fn default_browser()->String{"auto".to_string()}
impl Default for AppConfig{ fn default()->Self{ AppConfig{theme:None,cookies_dir:None,cookies_from_browser:"auto".into(),download_dir:None,write_metadata:None,default_limit:None} } }
pub const KNOWN_BROWSERS:[&str;11]=["chrome","edge","brave","firefox","zen","chromium","librewolf","waterfox","helium","opera","vivaldi"];
pub fn normalize_browser_pref(raw:Option<&str>)->String{
    match raw { None=> "auto".into(), Some(v)=>{ let t=v.trim(); let l=t.to_lowercase(); if l=="none"{"none".into()} else if l=="auto"||t.is_empty(){"auto".into()} else if KNOWN_BROWSERS.contains(&l.as_str()){l} else {t.to_string()} } }
}
pub fn get_default_config_path()->PathBuf{
    if let Ok(v)=std::env::var("OPEN_NAMI_CONFIG"){ if !v.trim().is_empty(){ return abs_path(&v); } }
    dirs::home_dir().unwrap_or_default().join(".open-nami").join("config.json")
}
pub fn abs_path(p:&str)->PathBuf{ let pb=PathBuf::from(p.trim()); if pb.is_absolute(){pb}else{ std::env::current_dir().unwrap_or_default().join(pb)} }
pub fn load_config()->AppConfig{ load_config_from(&get_default_config_path()) }
pub fn load_config_from(path:&std::path::Path)->AppConfig{
    let raw=match std::fs::read_to_string(path){Ok(r)=>r,Err(_)=>return AppConfig::default()};
    let v: serde_json::Value=match serde_json::from_str(&raw){Ok(v)=>v,Err(_)=>return AppConfig::default()};
    let get_s=|k:&str| v.get(k).and_then(|x|x.as_str()).map(|s|s.trim().to_string()).filter(|s|!s.is_empty()||k=="cookiesFromBrowser");
    AppConfig{
        theme: get_s("theme"),
        cookies_dir: get_s("cookiesDir"),
        cookies_from_browser: normalize_browser_pref(v.get("cookiesFromBrowser").and_then(|x|x.as_str())),
        download_dir: get_s("downloadDir"),
        write_metadata: v.get("writeMetadata").and_then(|x|x.as_bool()),
        default_limit: v.get("defaultLimit").and_then(|x|x.as_u64()),
    }
}
pub fn save_config(cfg:&AppConfig){ save_config_to(cfg,&get_default_config_path()); }
pub fn save_config_to(cfg:&AppConfig, path:&std::path::Path){
    if let Some(parent)=path.parent(){ let _=std::fs::create_dir_all(parent); #[cfg(unix)]{ use std::os::unix::fs::PermissionsExt; let _=std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700)); } }
    if let Ok(s)=serde_json::to_string_pretty(cfg){ let _=std::fs::write(path,s); #[cfg(unix)]{ use std::os::unix::fs::PermissionsExt; let _=std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)); } }
}
#[cfg(test)] mod tests{ use super::*; #[test] fn norm(){ assert_eq!(normalize_browser_pref(None),"auto"); assert_eq!(normalize_browser_pref(Some("NONE")),"none"); assert_eq!(normalize_browser_pref(Some("Chrome")),"chrome"); assert_eq!(normalize_browser_pref(Some("custom")),"custom"); } }