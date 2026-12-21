//! The browser's commands: bookmarks, history, the self-learning address bar, saved logins and other per-site data.

use cascade_cli::browsing::{self, Bookmark, LoginInfo, SiteStyle, Visit};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::DialogExt;

type Answer<T> = Result<T, String>;

fn ws() -> Answer<PathBuf> {
    crate::turns::workspace().map_err(|e| format!("{e:#}"))
}

fn fail(error: anyhow::Error) -> String {
    format!("{error:#}")
}

pub fn is_tab(label: &str) -> bool {
    label == crate::dock::USER
        || label
            .strip_prefix("dock-")
            .is_some_and(|n| !n.is_empty() && n.len() <= 6 && n.bytes().all(|b| b.is_ascii_digit()))
}

fn tab(app: &AppHandle, label: &str) -> Answer<tauri::Webview> {
    if !is_tab(label) && label != crate::dock::ASSISTANT {
        return Err("unknown browser tab".into());
    }
    app.get_webview(label).ok_or_else(|| "that tab is closed".to_string())
}

pub async fn run(webview: &tauri::Webview, source: String) -> Answer<Value> {
    let (sender, receiver) = tokio::sync::oneshot::channel();
    let slot = std::sync::Mutex::new(Some(sender));
    webview
        .eval_with_callback(source, move |json| {
            if let Some(sender) = slot.lock().unwrap_or_else(|e| e.into_inner()).take() {
                let _ = sender.send(json);
            }
        })
        .map_err(|e| e.to_string())?;
    match tokio::time::timeout(Duration::from_secs(15), receiver).await {
        Ok(Ok(text)) => Ok(serde_json::from_str(&text).unwrap_or(Value::Null)),
        _ => Err("the page did not answer".into()),
    }
}

/// Where a `!bang` in the address bar goes, as in Cascade Search: `rust traits !so` opens Stack Overflow's search.
#[tauri::command(async, rename_all = "snake_case")]
pub fn web_bang(text: String) -> Option<String> {
    cascade_cli::se::answers::bang(&text, &[])
}

/// Bangs whose key starts with `prefix`, as (key, site) pairs, for the address bar's suggestions.
#[tauri::command(async, rename_all = "snake_case")]
pub fn web_bangs(prefix: String) -> Vec<(String, String)> {
    let prefix = prefix.to_ascii_lowercase();
    cascade_cli::se::answers::BANGS
        .iter()
        .filter(|(k, _, _)| k.starts_with(&prefix))
        .take(12)
        .map(|(k, name, _)| (k.to_string(), name.to_string()))
        .collect()
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn web_bookmarks() -> Answer<Vec<Bookmark>> {
    browsing::bookmarks(&ws()?).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn web_bookmark(title: String, url: String, folder: String) -> Answer<Vec<Bookmark>> {
    browsing::bookmark(&ws()?, &title, &url, &folder).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn web_unbookmark(id: String) -> Answer<Vec<Bookmark>> {
    browsing::unbookmark(&ws()?, &id).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn web_history(query: String, limit: usize) -> Answer<Vec<Visit>> {
    browsing::history(&ws()?, &query, limit).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn web_forget(hours: Option<u32>, url: Option<String>) -> Answer<()> {
    browsing::forget(&ws()?, hours, url.as_deref()).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn web_suggest_learned(text: String) -> Answer<Vec<browsing::Suggestion>> {
    browsing::suggest_learned(&ws()?, &text).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn web_learn(text: String, picked: (String, String), skipped: Vec<(String, String)>) -> Answer<()> {
    browsing::learn_pick(&ws()?, &text, &picked, &skipped);
    Ok(())
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn web_suggest(text: String) -> Answer<Vec<(String, String)>> {
    browsing::suggest(&ws()?, &text).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn web_logins() -> Answer<Vec<LoginInfo>> {
    browsing::login_list(&ws()?).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn web_logins_here(app: AppHandle, label: String) -> Answer<Vec<LoginInfo>> {
    let url = tab(&app, &label)?.url().map_err(|e| e.to_string())?;
    browsing::login_for(&ws()?, url.as_str()).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn web_login_save(
    id: Option<String>,
    site: String,
    username: String,
    password: String,
    note: String,
) -> Answer<Vec<LoginInfo>> {
    browsing::login_save(&ws()?, id.as_deref(), &site, &username, &password, &note).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn web_login_remove(id: String) -> Answer<Vec<LoginInfo>> {
    browsing::login_remove(&ws()?, &id).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn web_login_reveal(id: String) -> Answer<String> {
    Ok(browsing::login_reveal(&ws()?, &id).map_err(fail)?.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn web_password_generate(length: usize, symbols: bool) -> Answer<String> {
    Ok(browsing::generate_password(length, symbols).map_err(fail)?.to_string())
}

const FILL: &str = r#"((u,p)=>{const vis=e=>e&&e.offsetParent!==null&&!e.disabled&&!e.readOnly;const set=(e,v)=>{const d=Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value');d.set.call(e,v);e.dispatchEvent(new Event('input',{bubbles:true}));e.dispatchEvent(new Event('change',{bubbles:true}));};const pw=[...document.querySelectorAll('input[type=password]')].find(vis);const fields=[...document.querySelectorAll('input')].filter(e=>vis(e)&&/^(text|email|tel|)$/i.test(e.type)&&/user|mail|login|name|id|account/i.test((e.name||'')+(e.id||'')+(e.autocomplete||'')+(e.placeholder||'')));let user=fields[0];if(pw){const all=[...document.querySelectorAll('input')];const at=all.indexOf(pw);const before=all.slice(0,at).reverse().find(e=>vis(e)&&/^(text|email|tel|)$/i.test(e.type));user=before||user;}if(user&&u)set(user,u);if(pw)set(pw,p);return {user:!!user,password:!!pw};})"#;

#[tauri::command(rename_all = "snake_case")]
pub async fn web_login_fill(app: AppHandle, label: String, id: String) -> Answer<Value> {
    let webview = tab(&app, &label)?;
    let url = webview.url().map_err(|e| e.to_string())?;
    let (username, password) = browsing::login_fill(&ws()?, &id, url.as_str()).map_err(fail)?;
    let script = format!(
        "{FILL}({},{})",
        serde_json::to_string(&username).map_err(|e| e.to_string())?,
        serde_json::to_string(password.as_str()).map_err(|e| e.to_string())?
    );
    run(&webview, script).await
}

const CAPTURE: &str = r#"(()=>{const pw=[...document.querySelectorAll('input[type=password]')].find(e=>e.value);if(!pw)return null;const all=[...document.querySelectorAll('input')];const at=all.indexOf(pw);const user=all.slice(0,at).reverse().find(e=>/^(text|email|tel|)$/i.test(e.type)&&e.value);return {site:location.origin,username:user?user.value:'',password:pw.value};})()"#;

#[derive(Serialize)]
pub struct Captured {
    site: String,
    username: String,
    password: String,
}

#[tauri::command(rename_all = "snake_case")]
pub async fn web_login_capture(app: AppHandle, label: String) -> Answer<Option<Captured>> {
    let webview = tab(&app, &label)?;
    let value = run(&webview, CAPTURE.into()).await?;
    let url = webview.url().map_err(|e| e.to_string())?;
    if value.is_null() {
        return Ok(None);
    }
    let site = value["site"].as_str().unwrap_or_default().to_string();
    if url.origin().ascii_serialization() != site || !site.starts_with("https://") {
        return Err("passwords are only saved from HTTPS pages".into());
    }
    Ok(Some(Captured {
        site,
        username: value["username"].as_str().unwrap_or_default().chars().take(300).collect(),
        password: value["password"].as_str().unwrap_or_default().chars().take(1024).collect(),
    }))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn web_import_passwords(app: AppHandle) -> Answer<Option<usize>> {
    let picker = app.dialog().file().set_title("Import passwords exported as CSV").add_filter("CSV", &["csv"]);
    let Some(chosen) =
        tauri::async_runtime::spawn_blocking(move || picker.blocking_pick_file()).await.map_err(|e| e.to_string())?
    else {
        return Ok(None);
    };
    let path = chosen.into_path().map_err(|e| e.to_string())?;
    let text = extras::zeroize::Zeroizing::new(
        String::from_utf8(cascade_cli::vault::read_bounded(&path, 16 << 20).map_err(fail)?)
            .map_err(|_| "the file is not UTF-8 text".to_string())?,
    );
    browsing::import_logins_csv(&ws()?, &text).map(Some).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn web_import_sources() -> Vec<browsing::Source> {
    browsing::sources()
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn web_import_bookmarks(path: String, browser: String) -> Answer<usize> {
    let known = browsing::sources().into_iter().any(|s| s.path == std::path::Path::new(&path));
    if !known {
        return Err("choose one of the browsers Cascade found, or import a file".into());
    }
    browsing::import_bookmarks(&ws()?, std::path::Path::new(&path), &browser).map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn web_import_file(app: AppHandle) -> Answer<Option<usize>> {
    let picker =
        app.dialog().file().set_title("Import bookmarks").add_filter("Bookmarks", &["html", "htm", "json", "jsonlz4"]);
    let Some(chosen) =
        tauri::async_runtime::spawn_blocking(move || picker.blocking_pick_file()).await.map_err(|e| e.to_string())?
    else {
        return Ok(None);
    };
    let path = chosen.into_path().map_err(|e| e.to_string())?;
    browsing::import_bookmarks(&ws()?, &path, "a file").map(Some).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn web_styles() -> Answer<BTreeMap<String, SiteStyle>> {
    browsing::styles(&ws()?).map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn web_style_save(
    app: AppHandle,
    label: Option<String>,
    site: String,
    style: SiteStyle,
) -> Answer<BTreeMap<String, SiteStyle>> {
    let saved = browsing::style_save(&ws()?, &site, style.clone()).map_err(fail)?;
    if let Some(webview) = label.and_then(|l| tab(&app, &l).ok()) {
        let _ = webview.eval("(()=>{['cascade-site-style','cascade-site-style-html'].forEach(i=>{const e=document.getElementById(i);if(e)e.remove()})})()");
        if let Some(script) = browsing::style_script(&style) {
            let _ = webview.eval(script);
        }
    }
    Ok(saved)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn web_find(app: AppHandle, label: String, text: String, backwards: bool) -> Answer<Value> {
    let webview = tab(&app, &label)?;
    let query = serde_json::to_string(&text.chars().take(200).collect::<String>()).map_err(|e| e.to_string())?;
    run(&webview, format!("(()=>{{const q={query};if(!q){{getSelection().removeAllRanges();return {{found:false}};}}return {{found:window.find(q,false,{backwards},true,false,false,false)}};}})()")).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn web_selection(app: AppHandle, label: String) -> Answer<String> {
    let webview = tab(&app, &label)?;
    let value = run(&webview, "(()=>String(getSelection()||'').slice(0,20000))()".into()).await?;
    Ok(value.as_str().unwrap_or_default().to_string())
}

#[tauri::command(rename_all = "snake_case")]
pub fn web_zoom(app: AppHandle, label: String, factor: f64) -> Answer<()> {
    if !(0.25..=5.0).contains(&factor) {
        return Err("zoom must be between 25% and 500%".into());
    }
    tab(&app, &label)?.set_zoom(factor).map_err(|e| e.to_string())
}

const READER: &str = r#"(()=>{const score=e=>(e.innerText||'').length-(e.querySelectorAll('a').length*40);let best=document.querySelector('article')||document.querySelector('main');if(!best){let top=0;document.querySelectorAll('div,section').forEach(e=>{const s=score(e);if(s>top&&e.querySelectorAll('p').length>=3){top=s;best=e;}});}best=best||document.body;const out=[];best.querySelectorAll('h1,h2,h3,p,li,blockquote,pre,img,figcaption').forEach(e=>{const t=e.tagName.toLowerCase();if(t==='img'){if(e.naturalWidth>200&&e.src.startsWith('https:'))out.push({t:'img',src:e.src,alt:e.alt||''});return;}const x=(e.innerText||'').trim();if(x&&x.length>1&&!e.closest('nav,footer,aside,form'))out.push({t,x:x.slice(0,4000)});});const by=document.querySelector('meta[name=author]');return {title:document.title,url:location.href,site:location.hostname,author:by?by.content:'',blocks:out.slice(0,800)};})()"#;

#[tauri::command(rename_all = "snake_case")]
pub async fn web_reader(app: AppHandle, label: String) -> Answer<Value> {
    run(&tab(&app, &label)?, READER.into()).await
}

const INSPECT: &str = r#"(()=>{const host=location.hostname;const site=h=>h.split('.').slice(-2).join('.');const nav=performance.getEntriesByType('navigation')[0]||{};const res=performance.getEntriesByType('resource');const kinds={};const hosts={};let bytes=0;const insecure=[];res.forEach(r=>{let h='';try{h=new URL(r.name).hostname}catch(e){}kinds[r.initiatorType]=(kinds[r.initiatorType]||0)+1;const b=r.transferSize||r.encodedBodySize||0;bytes+=b;const k=site(h);hosts[k]=hosts[k]||{host:k,count:0,bytes:0,third:k!==site(host)};hosts[k].count++;hosts[k].bytes+=b;if(r.name.startsWith('http:'))insecure.push(r.name);});const largest=res.map(r=>({url:r.name,kind:r.initiatorType,bytes:r.transferSize||r.encodedBodySize||0,ms:Math.round(r.duration)})).sort((a,b)=>b.bytes-a.bytes).slice(0,12);const q=s=>document.querySelectorAll(s).length;const meta=n=>{const m=document.querySelector(`meta[name="${n}"],meta[property="${n}"]`);return m?m.content:''};let ls=0,lsk=0;try{lsk=localStorage.length;for(let i=0;i<localStorage.length;i++){const k=localStorage.key(i);ls+=k.length+(localStorage.getItem(k)||'').length;}}catch(e){}const heads=[...document.querySelectorAll('h1,h2,h3')].slice(0,30).map(h=>({level:+h.tagName[1],text:(h.innerText||'').trim().slice(0,120)}));const scripts=[...document.scripts].map(s=>s.src).filter(Boolean).map(s=>{try{return new URL(s).hostname}catch(e){return ''}});return {url:location.href,title:document.title,secure:location.protocol==='https:',lang:document.documentElement.lang||'',timing:{dns:Math.round((nav.domainLookupEnd||0)-(nav.domainLookupStart||0)),connect:Math.round((nav.connectEnd||0)-(nav.connectStart||0)),wait:Math.round((nav.responseStart||0)-(nav.requestStart||0)),download:Math.round((nav.responseEnd||0)-(nav.responseStart||0)),interactive:Math.round(nav.domInteractive||0),loaded:Math.round(nav.loadEventEnd||nav.duration||0)},files:res.length,bytes,kinds,hosts:Object.values(hosts).sort((a,b)=>b.bytes-a.bytes).slice(0,20),largest,insecure:insecure.slice(0,20),cookies:document.cookie?document.cookie.split(';').length:0,storage:{keys:lsk,bytes:ls*2},dom:{elements:q('*'),images:q('img'),missingAlt:q('img:not([alt])'),links:q('a[href]'),forms:q('form'),passwords:q('input[type=password]'),iframes:q('iframe'),scripts:q('script'),inlineScripts:[...document.scripts].filter(s=>!s.src).length,styles:q('link[rel=stylesheet],style'),unlabeledButtons:[...document.querySelectorAll('button')].filter(b=>!(b.innerText||'').trim()&&!b.getAttribute('aria-label')&&!b.title).length},scriptHosts:[...new Set(scripts)].filter(h=>h&&site(h)!==site(host)).slice(0,30),meta:{description:meta('description'),viewport:meta('viewport'),robots:meta('robots'),ogTitle:meta('og:title'),canonical:(document.querySelector('link[rel=canonical]')||{}).href||''},headings:heads,errors:(window.__cascadeErrors||[]).slice(-20)};})()"#;

#[tauri::command(rename_all = "snake_case")]
pub async fn web_inspect(app: AppHandle, label: String) -> Answer<Value> {
    run(&tab(&app, &label)?, INSPECT.into()).await
}

const PICK_START: &str = r#"(()=>{if(window.__cascadePick)return true;const box=document.createElement('div');box.style.cssText='position:fixed;pointer-events:none;z-index:2147483647;border:2px solid #4c8dff;background:rgba(76,141,255,.15);border-radius:3px;transition:all .05s';document.documentElement.appendChild(box);const path=e=>{if(e.id)return '#'+CSS.escape(e.id);const parts=[];while(e&&e.nodeType===1&&e!==document.body&&parts.length<5){let s=e.tagName.toLowerCase();const c=[...e.classList].filter(x=>!/^\d|active|hover|open|show/.test(x)).slice(0,2);if(c.length)s+='.'+c.map(x=>CSS.escape(x)).join('.');const p=e.parentElement;if(p){const same=[...p.children].filter(x=>x.tagName===e.tagName);if(same.length>1&&!c.length)s+=`:nth-of-type(${same.indexOf(e)+1})`;}parts.unshift(s);if(e.id)break;e=p;}return parts.join(' > ');};const move=ev=>{const r=ev.target.getBoundingClientRect();Object.assign(box.style,{left:r.left+'px',top:r.top+'px',width:r.width+'px',height:r.height+'px'});};const click=ev=>{ev.preventDefault();ev.stopPropagation();window.__cascadePicked=path(ev.target);stop();};const key=ev=>{if(ev.key==='Escape'){window.__cascadePicked='';stop();}};const stop=()=>{removeEventListener('mousemove',move,true);removeEventListener('click',click,true);removeEventListener('keydown',key,true);box.remove();window.__cascadePick=false;};window.__cascadePicked=null;window.__cascadePick=true;addEventListener('mousemove',move,true);addEventListener('click',click,true);addEventListener('keydown',key,true);return true;})()"#;

#[tauri::command(rename_all = "snake_case")]
pub async fn web_pick(app: AppHandle, label: String, start: bool) -> Answer<Value> {
    let webview = tab(&app, &label)?;
    if start {
        return run(&webview, PICK_START.into()).await;
    }
    run(&webview, "(()=>window.__cascadePicked===undefined?null:window.__cascadePicked)()".into()).await
}

pub fn page_loaded(app: &AppHandle, label: &str, url: &str, private: bool) {
    let Ok(workspace) = ws() else { return };
    let Some(webview) = app.get_webview(label) else { return };
    let _ = webview.eval("(()=>{if(window.__cascadeErrors)return;window.__cascadeErrors=[];addEventListener('error',e=>{window.__cascadeErrors.push({message:String(e.message||'resource failed to load'),source:String(e.filename||(e.target&&(e.target.src||e.target.href))||''),line:e.lineno||0})},true);addEventListener('unhandledrejection',e=>{window.__cascadeErrors.push({message:'Unhandled promise: '+String(e.reason&&e.reason.message||e.reason),source:'',line:0})});})()");
    if let Ok(Some(style)) = browsing::style_for(&workspace, url)
        && let Some(script) = browsing::style_script(&style)
    {
        let _ = webview.eval(script);
    }
    if private || !is_tab(label) {
        return;
    }
    let target = url.to_string();
    let _ = webview.eval_with_callback("document.title", move |title| {
        let title: String = serde_json::from_str(&title).unwrap_or_default();
        // Sealing the history and teaching the suggestions happen off the window's thread, so pages keep painting.
        let (workspace, target) = (workspace.clone(), target.clone());
        tauri::async_runtime::spawn_blocking(move || {
            let _ = browsing::remember(&workspace, &target, &title);
            browsing::observe_page(&workspace, &title);
        });
    });
}

#[tauri::command(rename_all = "snake_case")]
pub async fn dock_title(app: AppHandle, label: String) -> Answer<Option<String>> {
    let value = run(&tab(&app, &label)?, "document.title".into()).await?;
    Ok(value.as_str().map(|t| t.chars().filter(|c| !c.is_control()).take(200).collect()))
}

/// lwlaf:begin
/// This module's commands on LwLaF, called the same way the frontend calls them through Tauri.
///
/// Note:
///
/// lwlaf:end
pub(crate) fn lwlaf_commands(builder: lwlaf::Builder) -> lwlaf::Builder {
    use crate::host;
    builder
        .command("web_bang", |args, _app| host::json(web_bang(host::arg::<String>(&args, "text")?)))
        .command("web_bangs", |args, _app| host::json(web_bangs(host::arg::<String>(&args, "prefix")?)))
        .command("web_bookmarks", |_args, _app| host::reply(web_bookmarks()))
        .command("web_bookmark", |args, _app| {
            host::reply(web_bookmark(
                host::arg::<String>(&args, "title")?,
                host::arg::<String>(&args, "url")?,
                host::arg::<String>(&args, "folder")?,
            ))
        })
        .command("web_unbookmark", |args, _app| host::reply(web_unbookmark(host::arg::<String>(&args, "id")?)))
        .command("web_history", |args, _app| {
            host::reply(web_history(host::arg::<String>(&args, "query")?, host::arg::<usize>(&args, "limit")?))
        })
        .command("web_forget", |args, _app| {
            host::reply(web_forget(
                host::arg::<Option<u32>>(&args, "hours")?,
                host::arg::<Option<String>>(&args, "url")?,
            ))
        })
        .command("web_suggest_learned", |args, _app| {
            host::reply(web_suggest_learned(host::arg::<String>(&args, "text")?))
        })
        .command("web_learn", |args, _app| {
            host::reply(web_learn(
                host::arg::<String>(&args, "text")?,
                host::arg::<(String, String)>(&args, "picked")?,
                host::arg::<Vec<(String, String)>>(&args, "skipped")?,
            ))
        })
        .command("web_suggest", |args, _app| host::reply(web_suggest(host::arg::<String>(&args, "text")?)))
        .command("web_logins", |_args, _app| host::reply(web_logins()))
        .command("web_login_save", |args, _app| {
            host::reply(web_login_save(
                host::arg::<Option<String>>(&args, "id")?,
                host::arg::<String>(&args, "site")?,
                host::arg::<String>(&args, "username")?,
                host::arg::<String>(&args, "password")?,
                host::arg::<String>(&args, "note")?,
            ))
        })
        .command("web_login_remove", |args, _app| host::reply(web_login_remove(host::arg::<String>(&args, "id")?)))
        .command("web_login_reveal", |args, _app| host::reply(web_login_reveal(host::arg::<String>(&args, "id")?)))
        .command("web_password_generate", |args, _app| {
            host::reply(web_password_generate(
                host::arg::<usize>(&args, "length")?,
                host::arg::<bool>(&args, "symbols")?,
            ))
        })
        .command("web_import_sources", |_args, _app| host::json(web_import_sources()))
        .command("web_import_bookmarks", |args, _app| {
            host::reply(web_import_bookmarks(
                host::arg::<String>(&args, "path")?,
                host::arg::<String>(&args, "browser")?,
            ))
        })
        .command("web_styles", |_args, _app| host::reply(web_styles()))
}
