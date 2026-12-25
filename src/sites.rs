use std::path::PathBuf;
use std::sync::Mutex;
use std::{fs, io};

use serde::{Deserialize, Serialize};
use tauri::Url;

/// A site the user added. Empty `next` / `skip` means the built-in button patterns are used.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Site {
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub next: String,
    #[serde(default)]
    pub skip: String,
    /// Logo address the site itself declares; learned on the first visit.
    #[serde(default)]
    pub icon: String,
}

pub struct Sites {
    path: PathBuf,
    list: Mutex<Vec<Site>>,
}

impl Sites {
    pub fn load(path: PathBuf) -> io::Result<Self> {
        let list = match fs::read(&path) {
            Ok(json) => match serde_json::from_slice(&json) {
                Ok(list) => list,
                Err(_) => {
                    // Keep the unreadable file so the next save does not overwrite it.
                    fs::rename(&path, path.with_extension("json.bad"))?;
                    Vec::new()
                }
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e),
        };
        Ok(Self { path, list: Mutex::new(list) })
    }

    pub fn list(&self) -> Vec<Site> {
        self.list.lock().unwrap().clone()
    }

    pub fn add(&self, site: Site) -> Result<Vec<Site>, String> {
        let site = cleaned(site)?;
        self.update(|list| {
            if list.iter().any(|s| s.url == site.url) {
                return Err("이미 추가한 주소입니다.".into());
            }
            list.push(site);
            Ok(())
        })
    }

    pub fn remove(&self, url: &str) -> Result<Vec<Site>, String> {
        self.update(|list| {
            list.retain(|s| s.url != url);
            Ok(())
        })
    }

    /// `icon` comes from the visited page, so only a plain web address is kept.
    pub fn learn_icon(&self, page: &Url, icon: &str) -> Result<(), String> {
        let Some(site) = site_for(&self.list(), page).cloned() else { return Ok(()) };
        let web = Url::parse(icon).is_ok_and(|u| matches!(u.scheme(), "http" | "https"));
        if !web || icon.len() > 2048 || icon == site.icon {
            return Ok(());
        }
        self.update(|list| {
            list.iter_mut().filter(|s| s.url == site.url).for_each(|s| s.icon = icon.into());
            Ok(())
        })?;
        Ok(())
    }

    fn update(&self, change: impl FnOnce(&mut Vec<Site>) -> Result<(), String>) -> Result<Vec<Site>, String> {
        let mut list = self.list.lock().unwrap();
        let mut new = list.clone();
        change(&mut new)?;
        self.save(&new).map_err(|e| format!("저장하지 못했습니다: {e}"))?;
        *list = new.clone();
        Ok(new)
    }

    fn save(&self, list: &[Site]) -> io::Result<()> {
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        // Write aside and swap, so a crash cannot leave half a file.
        let tmp = self.path.with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(list)?)?;
        fs::rename(tmp, &self.path)
    }
}

fn cleaned(site: Site) -> Result<Site, String> {
    let trim = |s: String| s.trim().to_string();
    let (name, url) = (trim(site.name), trim(site.url));
    if name.is_empty() {
        return Err("이름을 입력하세요.".into());
    }
    let url = if url.contains("://") { url } else { format!("https://{url}") };
    let url = Url::parse(&url)
        .ok()
        .filter(|u| matches!(u.scheme(), "http" | "https") && u.has_host())
        .ok_or("주소가 올바르지 않습니다.")?;
    Ok(Site { name, url: url.into(), next: trim(site.next), skip: trim(site.skip), icon: String::new() })
}

/// The added site the page belongs to; subdomains count, so www. or m. redirects still match.
pub fn site_for<'a>(list: &'a [Site], page: &Url) -> Option<&'a Site> {
    let page = page.host_str()?;
    list.iter().find(|s| {
        Url::parse(&s.url).ok().is_some_and(|u| {
            let host = u.host_str().unwrap_or_default();
            let host = host.strip_prefix("www.").unwrap_or(host);
            page == host || page.strip_suffix(host).is_some_and(|sub| sub.ends_with('.'))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site(name: &str, url: &str) -> Site {
        Site { name: name.into(), url: url.into(), next: " 다음편 ".into(), skip: String::new(), icon: String::new() }
    }

    #[test]
    fn input_is_cleaned_and_only_web_addresses_pass() {
        let ok = cleaned(site(" 라프텔 ", "laftel.net")).unwrap();
        assert_eq!((ok.name.as_str(), ok.url.as_str(), ok.next.as_str()), ("라프텔", "https://laftel.net/", "다음편"));
        for (name, url) in [("", "laftel.net"), ("a", ""), ("a", "file:///C:/x"), ("a", "javascript://x/%0aalert(1)")] {
            assert!(cleaned(site(name, url)).is_err(), "{name} {url}");
        }
    }

    #[test]
    fn page_matches_its_site_and_subdomains_only() {
        let list = [site("a", "https://www.laftel.net/")];
        let hit = |u: &str| site_for(&list, &Url::parse(u).unwrap()).is_some();
        assert!(hit("https://laftel.net/player/1") && hit("https://m.laftel.net/"));
        assert!(!hit("https://notlaftel.net/") && !hit("https://laftel.net.evil.com/"));
    }

    #[test]
    fn saved_sites_survive_restart_and_broken_file_is_kept() {
        let dir = std::env::temp_dir().join(format!("overlay-sites-{}", std::process::id()));
        let path = dir.join("sites.json");
        let sites = Sites::load(path.clone()).unwrap();
        sites.add(site("a", "a.com")).unwrap();
        assert!(sites.add(site("again", "https://a.com/")).is_err());
        sites.add(site("b", "b.com")).unwrap();
        sites.remove("https://a.com/").unwrap();
        assert_eq!(Sites::load(path.clone()).unwrap().list(), sites.list());
        assert_eq!(sites.list().len(), 1);

        let page = Url::parse("https://b.com/home").unwrap();
        sites.learn_icon(&page, "https://cdn.b.com/logo.png").unwrap();
        sites.learn_icon(&page, "data:image/png;base64,AAAA").unwrap();
        sites.learn_icon(&Url::parse("https://other.com/").unwrap(), "https://other.com/x.png").unwrap();
        assert_eq!(Sites::load(path.clone()).unwrap().list()[0].icon, "https://cdn.b.com/logo.png");

        fs::write(&path, "{broken").unwrap();
        assert!(Sites::load(path.clone()).unwrap().list().is_empty());
        assert_eq!(fs::read_to_string(dir.join("sites.json.bad")).unwrap(), "{broken");
        fs::remove_dir_all(dir).unwrap();
    }
}
