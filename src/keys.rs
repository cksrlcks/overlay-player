use std::io;
use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri_plugin_global_shortcut::{Modifiers, Shortcut};

use crate::store;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Play,
    Back,
    Forward,
    Skip,
    Next,
    Pin,
    Grow,
    Shrink,
    Fade,
    Unfade,
    SnapLeft,
    SnapRight,
    SnapTop,
    SnapBottom,
    NudgeLeft,
    NudgeRight,
    NudgeUp,
    NudgeDown,
}

/// Every function in display order, with the keys it starts with.
pub const ACTIONS: [(Action, &str, &[&str]); 18] = [
    (Action::Play, "재생 / 정지", &["F13", "Ctrl+Alt+KeyP"]),
    (Action::Back, "10초 뒤로", &["Ctrl+Alt+Comma"]),
    (Action::Forward, "10초 앞으로", &["Ctrl+Alt+Period"]),
    (Action::Skip, "오프닝 · 광고 건너뛰기", &["F14", "Ctrl+Alt+KeyS"]),
    (Action::Next, "다음 화", &["F15", "Ctrl+Alt+KeyN"]),
    (Action::Pin, "화면 고정 + 클릭 통과", &["Ctrl+Alt+KeyL"]),
    (Action::Grow, "창 크게", &["Ctrl+Alt+Equal"]),
    (Action::Shrink, "창 작게", &["Ctrl+Alt+Minus"]),
    (Action::Fade, "투명하게", &["Ctrl+Alt+BracketLeft"]),
    (Action::Unfade, "불투명하게", &["Ctrl+Alt+BracketRight"]),
    (Action::SnapLeft, "왼쪽 끝으로", &["Ctrl+Alt+Shift+ArrowLeft"]),
    (Action::SnapRight, "오른쪽 끝으로", &["Ctrl+Alt+Shift+ArrowRight"]),
    (Action::SnapTop, "위쪽 끝으로", &["Ctrl+Alt+Shift+ArrowUp"]),
    (Action::SnapBottom, "아래쪽 끝으로", &["Ctrl+Alt+Shift+ArrowDown"]),
    (Action::NudgeLeft, "왼쪽으로 조금", &["Ctrl+Alt+ArrowLeft"]),
    (Action::NudgeRight, "오른쪽으로 조금", &["Ctrl+Alt+ArrowRight"]),
    (Action::NudgeUp, "위로 조금", &["Ctrl+Alt+ArrowUp"]),
    (Action::NudgeDown, "아래로 조금", &["Ctrl+Alt+ArrowDown"]),
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Binding {
    pub key: String,
    pub action: Action,
}

pub struct Keys {
    path: PathBuf,
    list: Mutex<Vec<Binding>>,
}

impl Keys {
    pub fn load(path: PathBuf) -> io::Result<Self> {
        let list = store::load(&path)?.unwrap_or_else(defaults);
        Ok(Self { path, list: Mutex::new(list) })
    }

    pub fn list(&self) -> Vec<Binding> {
        self.list.lock().unwrap().clone()
    }

    /// Why the key cannot be added, if so.
    pub fn check(&self, key: &str) -> Result<(), String> {
        let new: Shortcut = key.parse().map_err(|_| "쓸 수 없는 키입니다.")?;
        if !is_spare(&new) {
            return Err("글자 · 방향키 같은 일반 키는 Ctrl 이나 Alt 와 함께 눌러 주세요. 혼자 쓰면 게임과 채팅에서 그 키가 눌리지 않습니다.".into());
        }
        match self.list().iter().find(|b| b.key.parse::<Shortcut>().is_ok_and(|k| k == new)) {
            Some(used) => Err(format!("이미 '{}'에 연결된 키입니다.", label(used.action))),
            None => Ok(()),
        }
    }

    pub fn add(&self, action: Action, key: String) -> Result<(), String> {
        self.check(&key)?;
        self.update(|list| list.push(Binding { key, action }))
    }

    pub fn remove(&self, key: &str) -> Result<(), String> {
        // A pinned window ignores the mouse, so without a key it could never be unpinned.
        if !self.list().iter().any(|b| b.action == Action::Pin && b.key != key) {
            return Err("화면 고정은 키로만 풀 수 있어서 키가 하나는 있어야 합니다. 다른 키를 먼저 추가하세요.".into());
        }
        self.update(|list| list.retain(|b| b.key != key))
    }

    pub fn reset(&self) -> Result<(), String> {
        self.update(|list| *list = defaults())
    }

    fn update(&self, change: impl FnOnce(&mut Vec<Binding>)) -> Result<(), String> {
        let mut list = self.list.lock().unwrap();
        let mut new = list.clone();
        change(&mut new);
        store::save(&self.path, &new)?;
        *list = new;
        Ok(())
    }
}

fn defaults() -> Vec<Binding> {
    ACTIONS
        .iter()
        .flat_map(|(action, _, keys)| keys.iter().map(|key| Binding { key: key.to_string(), action: *action }))
        .collect()
}

fn label(action: Action) -> &'static str {
    ACTIONS.iter().find(|(a, ..)| *a == action).map_or("", |(_, label, _)| label)
}

/// A registered key stops reaching every other program, so keys needed for typing or playing must come with a modifier.
fn is_spare(shortcut: &Shortcut) -> bool {
    let key = shortcut.key.to_string();
    shortcut.mods.intersects(Modifiers::CONTROL | Modifiers::ALT | Modifiers::SUPER)
        || key.strip_prefix('F').is_some_and(|n| n.parse::<u8>().is_ok())
        || ["Numpad", "Media", "AudioVolume", "Pause", "ScrollLock"].iter().any(|k| key.starts_with(k))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_keys_are_valid_and_unique() {
        let keys = Keys { path: PathBuf::new(), list: Mutex::new(Vec::new()) };
        for b in defaults() {
            keys.check(&b.key).unwrap();
            keys.list.lock().unwrap().push(b);
        }
    }

    #[test]
    fn keys_survive_restart_and_bad_changes_are_refused() {
        let dir = std::env::temp_dir().join(format!("overlay-keys-{}", std::process::id()));
        let path = dir.join("keys.json");
        let keys = Keys::load(path.clone()).unwrap();
        keys.add(Action::Back, "F16".into()).unwrap();
        for bad in ["F16", "f13", "Alt+Ctrl+KeyL", "Space", "Shift+KeyA", "ArrowLeft", "Ctrl", "nope"] {
            assert!(keys.add(Action::Play, bad.into()).is_err(), "{bad}");
        }
        assert!(keys.remove("Ctrl+Alt+KeyL").is_err());
        keys.add(Action::Pin, "F17".into()).unwrap();
        keys.remove("Ctrl+Alt+KeyL").unwrap();
        assert_eq!(Keys::load(path).unwrap().list(), keys.list());
        assert_eq!(keys.list().len(), defaults().len() + 1);
        keys.reset().unwrap();
        assert_eq!(Keys::load(dir.join("keys.json")).unwrap().list(), defaults());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
