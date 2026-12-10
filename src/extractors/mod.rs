use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use crate::parser::{ParsedProfile, SupportedPlatform};

pub mod instagram; pub mod tiktok; pub mod facebook; pub mod x;

#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize)]
#[serde(rename_all="lowercase")] pub enum MediaType{ Photo, Video }
impl MediaType{ pub fn as_str(&self)->&'static str{match self{MediaType::Photo=>"photo",MediaType::Video=>"video"}} }

#[derive(Debug,Clone,Serialize,Deserialize,Default)]
pub struct MediaItem{
    pub id:String, pub url:String, pub filename:String, pub extension:String,
    #[serde(rename="type")] pub typ:String,
    #[serde(skip_serializing_if="Option::is_none")] pub caption:Option<String>,
    #[serde(skip_serializing_if="Option::is_none")] pub date:Option<i64>,
    #[serde(skip_serializing_if="Option::is_none")] pub width:Option<i64>,
    #[serde(skip_serializing_if="Option::is_none")] pub height:Option<i64>,
    #[serde(rename="thumbnailUrl",skip_serializing_if="Option::is_none")] pub thumbnail_url:Option<String>,
    #[serde(skip_serializing_if="Option::is_none")] pub author:Option<String>,
    #[serde(skip_serializing_if="Option::is_none")] pub platform:Option<String>,
    #[serde(rename="carouselId",skip_serializing_if="Option::is_none")] pub carousel_id:Option<String>,
    #[serde(rename="carouselIndex",skip_serializing_if="Option::is_none")] pub carousel_index:Option<i64>,
    #[serde(rename="carouselTotal",skip_serializing_if="Option::is_none")] pub carousel_total:Option<i64>,
    #[serde(skip_serializing_if="Option::is_none")] pub metadata:Option<serde_json::Value>,
}
impl MediaItem{
    pub fn is_video(&self)->bool{ self.typ=="video" }
    pub fn ext_clean(&self)->String{ self.extension.trim_start_matches('.').to_string() }
}
#[derive(Debug,Clone,Copy,PartialEq,Eq)] pub enum SubDir{ Photos, Videos, Stories, Highlights, All }
impl SubDir{ pub fn name(&self)->&'static str{match self{SubDir::Photos=>"Photos",SubDir::Videos=>"Videos",SubDir::Stories=>"Stories",SubDir::Highlights=>"Highlights",SubDir::All=>"All"}} pub fn from_name(s:&str)->Self{match s{"Photos"=>SubDir::Photos,"Videos"=>SubDir::Videos,"Stories"=>SubDir::Stories,"Highlights"=>SubDir::Highlights,_=>SubDir::All}} }
#[derive(Debug,Clone)] pub struct ExtractOptions{ pub sub_dir:SubDir, pub cookie_path:Option<std::path::PathBuf>, pub since:Option<i64>, pub until:Option<i64>, pub limit:Option<u64>, pub initial_cursor:Option<String>, pub early_exit_threshold:Option<u32> }
pub type ExtractResult = Result<(Vec<MediaItem>, HashMap<String,String>), String>;
pub trait Extractor{
    fn platform(&self)->SupportedPlatform;
    fn extract(&self, profile:&ParsedProfile, options:&ExtractOptions, on_progress:&mut dyn FnMut(&str,usize,&str)) -> ExtractResult;
}
pub fn get_extractor(platform:SupportedPlatform)->Box<dyn Extractor+Send+Sync>{
    match platform{ SupportedPlatform::Instagram=>Box::new(instagram::InstagramExtractor::new()), SupportedPlatform::Tiktok=>Box::new(tiktok::TikTokExtractor::new()), SupportedPlatform::Facebook=>Box::new(facebook::FacebookExtractor::new()), SupportedPlatform::X=>Box::new(x::XExtractor::new()) }
}
pub fn debug_log(platform:&str,endpoint:&str,err:&str){ if std::env::var("DEBUG").is_ok()||std::env::var("OPEN_NAMI_DEBUG").is_ok(){ eprintln!("[open-nami:{}] {} fallback: {}",platform,endpoint,err); } }
pub fn get_str(v:&serde_json::Value, keys:&[&str])->Option<String>{ for k in keys{ if let Some(s)=v.get(*k).and_then(|x|x.as_str()){return Some(s.to_string());} if let Some(n)=v.get(*k).and_then(|x|x.as_i64()){return Some(n.to_string());} } None }
pub fn get_i64(v:&serde_json::Value, keys:&[&str])->Option<i64>{ for k in keys{ if let Some(n)=v.get(*k).and_then(|x|x.as_i64()){return Some(n);} if let Some(n)=v.get(*k).and_then(|x|x.as_f64()){return Some(n as i64);} } None }