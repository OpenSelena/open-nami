use std::collections::HashMap;
use std::time::Duration;
use reqwest::blocking::{Client, Response};
use crate::cookies::{load_cookies_from_path, format_cookie_header};

pub const DEFAULT_USER_AGENT:&str="Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
pub fn default_chrome_headers()->Vec<(String,String)>{
    vec![("User-Agent".into(),DEFAULT_USER_AGENT.into()),("sec-ch-ua".into(),"\"Google Chrome\";v=\"131\", \"Chromium\";v=\"131\", \"Not_A Brand\";v=\"24\"".into()),("sec-ch-ua-mobile".into(),"?0".into()),("sec-ch-ua-platform".into(),"\"Windows\"".into()),("Accept".into(),"*/*".into()),("Accept-Language".into(),"en-US,en;q=0.9".into())]
}
pub fn sleep_ms(ms:u64){ std::thread::sleep(Duration::from_millis(ms)); }
pub fn sleep_jitter(min_ms:u64,max_ms:u64){
    let ms=if max_ms>min_ms{ use rand::Rng; min_ms+rand::thread_rng().gen_range(0..(max_ms-min_ms)) }else{min_ms};
    sleep_ms(ms);
}
pub struct HttpClient{
    client: Option<Client>,
    pub headers: HashMap<String,String>,
    pub cookies: HashMap<String,String>,
    cache: HashMap<String,HashMap<String,String>>,
}
impl Clone for HttpClient{ fn clone(&self)->Self{ HttpClient{client:self.client.clone(),headers:self.headers.clone(),cookies:self.cookies.clone(),cache:self.cache.clone()} } }
impl Default for HttpClient{ fn default()->Self{ Self::new(None) } }
impl HttpClient{
    pub fn new(extra:Option<HashMap<String,String>>)->Self{
        let mut headers:HashMap<String,String>=default_chrome_headers().into_iter().collect();
        if let Some(e)=extra{ for (k,v) in e{headers.insert(k,v);} }
        HttpClient{client:None,headers,cookies:HashMap::new(),cache:HashMap::new()}
    }
    fn client(&self)->Client{
        if let Some(c)=&self.client{return c.clone();}
        Client::builder().timeout(Duration::from_secs(30)).redirect(reqwest::redirect::Policy::limited(10)).build().unwrap_or_else(|_|Client::new())
    }
    fn set_client(&mut self,c:Client){self.client=Some(c);}
    pub fn set_cookie(&mut self,name:&str,value:&str){self.cookies.insert(name.to_string(),value.to_string());}
    pub fn set_header(&mut self,name:&str,value:&str){self.headers.insert(name.to_string(),value.to_string());}
    fn cached_cookies(&mut self,path:&std::path::Path,domain:Option<&str>)->HashMap<String,String>{
        let key=format!("{}::{}",path.to_string_lossy(),domain.unwrap_or(""));
        if let Some(c)=self.cache.get(&key){return c.clone();}
        let loaded=load_cookies_from_path(path,domain);
        self.cache.insert(key,loaded.clone()); loaded
    }
    pub fn request(&mut self, method:reqwest::Method, url:&str, body:Option<String>, extra_headers:Option<&HashMap<String,String>>, cookie_path:Option<&std::path::Path>, cookie_domain:Option<&str>, retries:u32, timeout_ms:u64)->Result<Response,String>{
        let mut cookie_header=String::new();
        if let Some(p)=cookie_path{ let from=self.cached_cookies(p,cookie_domain); let mut merged=self.cookies.clone(); for (k,v) in from{merged.insert(k,v);} cookie_header=format_cookie_header(&merged); }
        else if !self.cookies.is_empty(){ cookie_header=format_cookie_header(&self.cookies); }
        let mut last_err=String::new();
        for attempt in 0..=retries{
            let client=self.client();
            let mut req=client.request(method.clone(),url);
            if timeout_ms>0{ req=req.timeout(Duration::from_millis(timeout_ms)); }
            for (k,v) in &self.headers{ req=req.header(k,v); }
            if let Some(eh)=extra_headers{ for (k,v) in eh{ if k.eq_ignore_ascii_case("cookie"){continue;} req=req.header(k,v); } }
            if !cookie_header.is_empty(){ req=req.header("Cookie",&cookie_header); }
            if let Some(b)=&body{ req=req.body(b.clone()); }
            match req.send(){
                Ok(resp)=>{
                    let status=resp.status().as_u16();
                    if (status==429||status>=500)&&attempt<retries{
                        let backoff=std::cmp::min(1000*(attempt as u64+1),2500);
                        sleep_ms(backoff); continue;
                    }
                    return Ok(resp);
                }
                Err(e)=>{ last_err=e.to_string(); if attempt<retries{ sleep_ms(1000*(attempt as u64+1)); } }
            }
        }
        Err(last_err)
    }
    pub fn fetch_text(&mut self,url:&str, cookie_path:Option<&std::path::Path>, cookie_domain:Option<&str>, retries:u32, timeout_ms:u64, headers:Option<&HashMap<String,String>>)->Result<String,String>{
        let resp=self.request(reqwest::Method::GET,url,None,headers,cookie_path,cookie_domain,retries,timeout_ms)?;
        let status=resp.status();
        if !status.is_success(){ return Err(format!("HTTP {} ({}) for {}",status.as_u16(),status.canonical_reason().unwrap_or(""),url)); }
        resp.text().map_err(|e|e.to_string())
    }
    pub fn fetch_json(&mut self,url:&str, cookie_path:Option<&std::path::Path>, cookie_domain:Option<&str>, retries:u32, timeout_ms:u64, headers:Option<&HashMap<String,String>>, method:reqwest::Method, body:Option<String>)->Result<serde_json::Value,String>{
        let mut hdrs:HashMap<String,String>=HashMap::new();
        hdrs.insert("Accept".into(),"application/json, text/plain, */*".into());
        if let Some(h)=headers{ for (k,v) in h{hdrs.insert(k.clone(),v.clone());} }
        let resp=self.request(method,url,body,Some(&hdrs),cookie_path,cookie_domain,retries,timeout_ms)?;
        let status=resp.status();
        if !status.is_success(){ return Err(format!("HTTP {} ({}) for {}",status.as_u16(),status.canonical_reason().unwrap_or(""),url)); }
        let text=resp.text().map_err(|e|e.to_string())?;
        let clean=strip_json_prefix(&text);
        serde_json::from_str(clean).map_err(|e|format!("JSON parse: {}",e))
    }
    pub fn get_json(&mut self,url:&str,cookie_path:Option<&std::path::Path>,domain:Option<&str>,retries:u32,timeout_ms:u64,headers:Option<&HashMap<String,String>>)->Result<serde_json::Value,String>{ self.fetch_json(url,cookie_path,domain,retries,timeout_ms,headers,reqwest::Method::GET,None) }
}
pub fn strip_json_prefix(text:&str)->&str{
    let t=text.trim_start();
    for p in ["for (;;);",")]}',"]{ if let Some(r)=t.strip_prefix(p){return r.trim_start();} }
    t
}
pub fn url_encode(s:&str)->String{
    let mut out=String::new();
    for b in s.bytes(){ match b{ b'A'..=b'Z'|b'a'..=b'z'|b'0'..=b'9'|b'-'|b'_'|b'.'|b'~'=>out.push(b as char), _=>out.push_str(&format!("%{:02X}",b)) } }
    out
}
#[cfg(test)] mod tests{ use super::*; #[test] fn enc(){ assert_eq!(url_encode("a b/c"),"a%20b%2Fc"); } }