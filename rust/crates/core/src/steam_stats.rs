//! The achievements of whoever is signed in to Steam on this PC, from the files Steam keeps them in. Nothing
//! is asked of Steam, so a private profile and being offline make no difference.

use crate::scanning::STEAM_KEY;
use crate::winutil::{registry_dword, registry_string, HKEY_CURRENT_USER};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub struct Achievement {
    pub name: String,
    pub about: String,
    pub icon: Option<String>,
    /// Its text gives something away.
    pub hidden: bool,
    /// When it was unlocked, in seconds since 1970.
    pub unlocked: Option<i64>,
}

/// Unlocked ones first, the latest of them on top. `None` when Steam knows nothing about this game here.
pub fn achievements(app_id: u32) -> Option<Vec<Achievement>> {
    let steam = PathBuf::from(registry_string(HKEY_CURRENT_USER, STEAM_KEY, "SteamPath")?);
    let stats = steam.join(r"appcache\stats");
    let schema = std::fs::read(stats.join(format!("UserGameStatsSchema_{app_id}.bin"))).ok()?;
    let own = account(&stats, app_id).and_then(|account| std::fs::read(stats.join(format!("UserGameStats_{account}_{app_id}.bin"))).ok());
    let list = read(app_id, &schema, own.as_deref().unwrap_or_default());
    (!list.is_empty()).then_some(list)
}

/// Who is signed in, or else who played this game last.
fn account(stats: &Path, app_id: u32) -> Option<u32> {
    let active = registry_dword(HKEY_CURRENT_USER, &format!(r"{STEAM_KEY}\ActiveProcess"), "ActiveUser").filter(|&id| id != 0);
    active.or_else(|| {
        let ending = format!("_{app_id}.bin");
        let files = std::fs::read_dir(stats).ok()?.flatten().filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let account = name.strip_prefix("UserGameStats_")?.strip_suffix(&ending)?.parse().ok()?;
            Some((entry.metadata().ok()?.modified().ok()?, account))
        });
        files.max_by_key(|(at, _)| *at).map(|(_, account)| account)
    })
}

fn read(app_id: u32, schema: &[u8], own: &[u8]) -> Vec<Achievement> {
    let (schema, own) = (Node::parse(schema), Node::parse(own));
    let Some(schema) = schema.first() else { return Vec::new() };
    let mut list = Vec::new();
    for (stat, details) in schema.get("stats").children() {
        for (bit, achievement) in details.get("bits").children() {
            let display = achievement.get("display");
            let text = |key: &str| {
                let text = display.get(key);
                text.get("english").text().or_else(|| text.text()).unwrap_or_default().to_owned()
            };
            let name = text("name");
            if name.is_empty() {
                continue;
            }
            let unlocked = own.first().map_or(0, |own| own.get(stat).get("AchievementTimes").get(bit).number());
            let icon = display.get("icon").text().filter(|i| !i.is_empty());
            list.push(Achievement {
                name,
                about: text("desc"),
                icon: icon.map(|i| format!("https://shared.steamstatic.com/community_assets/images/apps/{app_id}/{i}")),
                hidden: display.get("hidden").number() != 0 || display.get("hidden").text() == Some("1"),
                unlocked: (unlocked > 0).then_some(unlocked),
            });
        }
    }
    list.sort_by_key(|a| std::cmp::Reverse(a.unlocked));
    list
}

/// Valve's binary KeyValues.
#[derive(Debug)]
enum Node {
    Object(BTreeMap<String, Node>),
    Text(String),
    Number(i64),
}

static NOTHING: Node = Node::Number(0);

impl Node {
    fn parse(bytes: &[u8]) -> Node {
        // Whatever could be read of a file that is cut off or odd.
        Self::object(&mut &*bytes, 0)
    }

    fn object(bytes: &mut &[u8], depth: u32) -> Node {
        let mut children = BTreeMap::new();
        while depth < 32 {
            let Some((&kind, rest)) = bytes.split_first() else { break };
            *bytes = rest;
            if kind == 8 {
                break;
            }
            let Some(key) = take_text(bytes) else { break };
            let value = match kind {
                0 => Self::object(bytes, depth + 1),
                1 => match take_text(bytes) {
                    Some(text) => Node::Text(text),
                    None => break,
                },
                2 | 3 | 4 | 6 => match take(bytes) {
                    Some(four) => Node::Number(i32::from_le_bytes(four) as i64),
                    None => break,
                },
                7 | 10 => match take(bytes) {
                    Some(eight) => Node::Number(i64::from_le_bytes(eight)),
                    None => break,
                },
                _ => break,
            };
            children.insert(key, value);
        }
        Node::Object(children)
    }

    fn children(&self) -> impl Iterator<Item = (&str, &Node)> {
        let map = match self {
            Node::Object(map) => Some(map),
            _ => None,
        };
        map.into_iter().flatten().map(|(k, v)| (k.as_str(), v))
    }

    fn first(&self) -> Option<&Node> {
        self.children().next().map(|(_, node)| node)
    }

    fn get(&self, key: &str) -> &Node {
        self.children().find(|(k, _)| *k == key).map_or(&NOTHING, |(_, node)| node)
    }

    fn text(&self) -> Option<&str> {
        match self {
            Node::Text(text) => Some(text),
            _ => None,
        }
    }

    fn number(&self) -> i64 {
        match self {
            Node::Number(number) => *number,
            _ => 0,
        }
    }
}

fn take<const N: usize>(bytes: &mut &[u8]) -> Option<[u8; N]> {
    let (head, rest) = bytes.split_first_chunk()?;
    *bytes = rest;
    Some(*head)
}

fn take_text(bytes: &mut &[u8]) -> Option<String> {
    let end = bytes.iter().position(|&b| b == 0)?;
    let text = String::from_utf8_lossy(&bytes[..end]).into_owned();
    *bytes = &bytes[end + 1..];
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn object(key: &str, inside: &[u8]) -> Vec<u8> {
        [&[0], key.as_bytes(), &[0], inside, &[8]].concat()
    }
    fn string(key: &str, value: &str) -> Vec<u8> {
        [&[1], key.as_bytes(), &[0], value.as_bytes(), &[0]].concat()
    }
    fn int(key: &str, value: i32) -> Vec<u8> {
        [&[2], key.as_bytes(), &[0], &value.to_le_bytes()[..]].concat()
    }

    #[test]
    fn reads_achievements_latest_first() {
        let one = |name: &str| {
            let words = [object("name", &string("english", name)), object("desc", &string("english", "Do it")), string("icon", "a.jpg"), string("hidden", "0")].concat();
            object("display", &words)
        };
        let bits = object("bits", &[object("0", &one("First")), object("1", &one("Second")), object("2", &one("Third"))].concat());
        let schema = object("7", &object("stats", &object("1", &bits)));
        let times = object("AchievementTimes", &[int("0", 100), int("2", 300)].concat());
        let own = object("cache", &object("1", &[int("data", -1), times].concat()));

        let list = read(7, &schema, &own);
        assert_eq!(list.iter().map(|a| (a.name.as_str(), a.unlocked)).collect::<Vec<_>>(), [("Third", Some(300)), ("First", Some(100)), ("Second", None)]);
        assert_eq!(list[0].icon.as_deref(), Some("https://shared.steamstatic.com/community_assets/images/apps/7/a.jpg"));
        assert!(read(7, &schema, &[]).iter().all(|a| a.unlocked.is_none()));
        for cut in 0..schema.len() {
            read(7, &schema[..cut], &own[..cut.min(own.len())]); // never panics on a broken file
        }
    }
}
