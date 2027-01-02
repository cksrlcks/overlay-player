use std::io;
use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::Url;

use crate::store;

/// Always in the list; their logos are bundled.
const BUILT_IN: [(&str, &str, &str); 5] = [
    ("https://www.netflix.com/browse", "넷플릭스", "/logos/netflix.svg"),
    ("https://www.youtube.com/", "유튜브", "/logos/youtube.svg"),
    ("https://www.youtube.com/shorts", "쇼츠", "/logos/shorts.svg"),
    ("https://www.coupangplay.com/", "쿠팡플레이", "/logos/coupangplay.png"),
    ("https://www.disneyplus.com/", "디즈니+", "/logos/disneyplus.svg"),
];

/// A site on the start page, in the user's order. Empty `next` / `skip` means the built-in button patterns are used.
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

impl Site {
    /// Only bundled logos are local paths; an added site can never get one.
    fn is_built_in(&self) -> bool {
        self.icon.starts_with('/')
    }
}

pub struct Sites {
    path: PathBuf,
    list: Mutex<Vec<Site>>,
}

impl Sites {
    pub fn load(path: PathBuf) -> io::Result<Self> {
        let mut list: Vec<Site> = store::load(&path)?.unwrap_or_default();
        // One that is new in this version goes right after the built-in before it.
        let mut at = 0;
        for (url, name, icon) in BUILT_IN {
            match list.iter().position(|s| s.url == url) {
                Some(found) => {
                    list[found].icon = icon.into();
                    at = found;
                }
                None => list.insert(
                    at,
                    Site { name: name.into(), url: url.into(), next: String::new(), skip: String::new(), icon: icon.into() },
                ),
            }
            at += 1;
        }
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
            list.retain(|s| s.url != url || s.is_built_in());
            Ok(())
        })
    }

    /// Sites missing from `urls` go last.
    pub fn order(&self, urls: &[String]) -> Result<Vec<Site>, String> {
        self.update(|list| {
            list.sort_by_key(|s| urls.iter().position(|u| *u == s.url).unwrap_or(usize::MAX));
            Ok(())
        })
    }

    /// `icon` comes from the visited page, so only a plain web address is kept.
    pub fn learn_icon(&self, page: &Url, icon: &str) -> Result<(), String> {
        let Some(site) = site_for(&self.list(), page).cloned() else { return Ok(()) };
        let web = Url::parse(icon).is_ok_and(|u| matches!(u.scheme(), "http" | "https"));
        if !web || site.is_built_in() || icon.len() > 2048 || icon == site.icon {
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
        store::save(&self.path, &new)?;
        *list = new.clone();
        Ok(new)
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

/// YouTube's vertical player, which gets a window of its own shape.
pub fn is_shorts(page: &Url) -> bool {
    matches!(page.host_str(), Some("www.youtube.com" | "m.youtube.com" | "youtube.com"))
        && page.path_segments().is_some_and(|mut path| path.next() == Some("shorts"))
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
    use std::fs;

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
    fn only_youtube_shorts_are_shorts() {
        let shorts = |u: &str| is_shorts(&Url::parse(u).unwrap());
        assert!(shorts(BUILT_IN[2].0) && shorts("https://www.youtube.com/shorts/abc?feature=share"));
        for other in ["http://tauri.localhost/", BUILT_IN[1].0, "https://www.youtube.com/shortsfoo", "https://www.youtube.com/watch?v=shorts", "https://evil.com/shorts/abc"] {
            assert!(!shorts(other), "{other}");
        }
    }

    #[test]
    fn a_new_built_in_site_lands_after_the_one_before_it() {
        let dir = std::env::temp_dir().join(format!("overlay-new-site-{}", std::process::id()));
        let path = dir.join("sites.json");
        let [netflix, youtube, shorts, coupang, disney] = BUILT_IN.map(|(url, ..)| url);
        store::save(&path, &vec![site("c", coupang), site("y", youtube), site("a", "https://a.com/"), site("n", netflix)]).unwrap();
        let urls: Vec<_> = Sites::load(path).unwrap().list().into_iter().map(|s| s.url).collect();
        assert_eq!(urls, [coupang, disney, youtube, shorts, "https://a.com/", netflix]);
        fs::remove_dir_all(dir).unwrap();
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
        assert_eq!(sites.list().len(), BUILT_IN.len() + 1);

        let urls = || sites.list().into_iter().map(|s| s.url).collect::<Vec<_>>();
        let (netflix, youtube) = (BUILT_IN[0].0, BUILT_IN[1].0);
        sites.remove(netflix).unwrap();
        sites.order(&["https://b.com/".into(), youtube.into()]).unwrap();
        assert_eq!(urls()[..3], ["https://b.com/", youtube, netflix]);
        assert_eq!(Sites::load(path.clone()).unwrap().list(), sites.list());
        sites.learn_icon(&Url::parse(youtube).unwrap(), "https://evil.com/x.png").unwrap();
        assert!(sites.list()[1].is_built_in());

        let page = Url::parse("https://b.com/home").unwrap();
        sites.learn_icon(&page, "https://cdn.b.com/logo.png").unwrap();
        sites.learn_icon(&page, "data:image/png;base64,AAAA").unwrap();
        sites.learn_icon(&Url::parse("https://other.com/").unwrap(), "https://other.com/x.png").unwrap();
        assert_eq!(Sites::load(path.clone()).unwrap().list()[0].icon, "https://cdn.b.com/logo.png");

        fs::write(&path, "{broken").unwrap();
        assert_eq!(Sites::load(path.clone()).unwrap().list().len(), BUILT_IN.len());
        assert_eq!(fs::read_to_string(dir.join("sites.json.bad")).unwrap(), "{broken");
        fs::remove_dir_all(dir).unwrap();
    }
}
