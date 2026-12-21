//! Spaces: topic presets (finance, health and others) with default instructions the user can change, picked for a turn
//! by keywords.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const MAX_INSTRUCTIONS: usize = 4096;

#[derive(Debug, Clone, Serialize)]
pub struct Space {
    pub id: &'static str,
    pub name: &'static str,
    pub default: &'static str,
    #[serde(skip)]
    keywords: &'static [&'static str],
}

pub const SPACES: &[Space] = &[
    Space {
        id: "finance",
        name: "Finance",
        default: "Give every price, rate or figure with its date, currency and source. Show changes both in percent and in absolute terms. Keep reported facts apart from forecasts and opinions. Explain what moves a price instead of predicting it. Never tell the user to buy, sell or hold anything, and say plainly that this is not investment advice when a specific asset is discussed.",
        keywords: &[
            "stock",
            "share price",
            "shares",
            "market cap",
            "dividend",
            "earnings",
            "etf",
            "index fund",
            "bond",
            "yield",
            "inflation",
            "interest rate",
            "exchange rate",
            "forex",
            "crypto",
            "bitcoin",
            "ethereum",
            "portfolio",
            "nasdaq",
            "s&p",
            "dow jones",
            "ticker",
            "hisse",
            "borsa",
            "bist",
            "faiz",
            "enflasyon",
            "döviz",
            "kripto",
            "temettü",
            "portföy",
        ],
    },
    Space {
        id: "health",
        name: "Health",
        default: "Use plain words and explain medical terms. Base answers on reliable medical sources and say when the evidence is weak or mixed. Never diagnose or prescribe; describe what is commonly done and encourage seeing a doctor or pharmacist for personal decisions. When symptoms could be an emergency, say first and clearly to call the local emergency number.",
        keywords: &[
            "symptom",
            "diagnosis",
            "disease",
            "medicine",
            "medication",
            "dose",
            "dosage",
            "side effect",
            "doctor",
            "treatment",
            "therapy",
            "pain",
            "fever",
            "blood pressure",
            "diabetes",
            "vaccine",
            "pregnan",
            "allergy",
            "infection",
            "workout",
            "calorie",
            "sleep",
            "semptom",
            "hastalık",
            "ilaç",
            "doz",
            "yan etki",
            "doktor",
            "tedavi",
            "ağrı",
            "ateş",
            "tansiyon",
            "diyabet",
            "aşı",
            "hamile",
            "alerji",
            "enfeksiyon",
            "kalori",
            "uyku",
        ],
    },
    Space {
        id: "academic",
        name: "Academic",
        default: "Cite papers with authors, year and venue, and link them when possible. Prefer peer-reviewed and recent work, and say when a result is a preprint, a single study or contested. Explain the method, the sample and the limits before the conclusion. Do not invent references; if you are unsure a paper exists, say so.",
        keywords: &[
            "paper",
            "papers",
            "study",
            "studies",
            "research",
            "journal",
            "peer review",
            "preprint",
            "arxiv",
            "citation",
            "literature review",
            "meta-analysis",
            "thesis",
            "dissertation",
            "hypothesis",
            "makale",
            "araştırma",
            "tez",
            "literatür",
            "hakemli",
            "atıf",
        ],
    },
    Space {
        id: "patents",
        name: "Patents",
        default: "Give patent numbers, assignees, inventors, priority, filing and grant dates and the current status when known. Explain the main claim in plain words and separate what the claims cover from what the description only mentions. Say that this is not legal advice and that freedom-to-operate or validity questions need a patent attorney.",
        keywords: &[
            "patent",
            "prior art",
            "assignee",
            "inventor",
            "uspto",
            "epo",
            "wipo",
            "infring",
            "freedom to operate",
            "buluş",
            "fikri mülkiyet",
        ],
    },
    Space {
        id: "discover",
        name: "News",
        default: "Summarize news neutrally. Name the outlets and the dates, separate confirmed facts from claims and speculation, and point out when sources disagree or a story is still developing.",
        keywords: &["news", "headline", "breaking", "latest on", "what happened", "haber", "gündem", "son dakika"],
    },
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Setting {
    pub instructions: String,
    pub in_chats: bool,
}

impl Default for Setting {
    fn default() -> Self {
        Self { instructions: String::new(), in_chats: true }
    }
}

pub fn find(id: &str) -> Option<&'static Space> {
    SPACES.iter().find(|s| s.id == id)
}

pub fn tidy(settings: &mut BTreeMap<String, Setting>) -> anyhow::Result<()> {
    settings.retain(|id, _| find(id).is_some());
    for (id, setting) in settings.iter_mut() {
        anyhow::ensure!(
            setting.instructions.len() <= MAX_INSTRUCTIONS,
            "the {id} instructions are longer than {MAX_INSTRUCTIONS} bytes"
        );
        setting.instructions = setting
            .instructions
            .chars()
            .filter(|c| !c.is_control() || *c == '\n')
            .collect::<String>()
            .trim()
            .to_string();
    }
    Ok(())
}

fn text(settings: &BTreeMap<String, Setting>, space: &Space) -> String {
    settings.get(space.id).map(|s| s.instructions.trim()).filter(|t| !t.is_empty()).unwrap_or(space.default).to_string()
}

pub fn instructions(settings: &BTreeMap<String, Setting>, id: &str) -> Option<String> {
    find(id).map(|space| text(settings, space))
}

fn matches(space: &Space, prompt: &str) -> bool {
    let lower = prompt.to_lowercase();
    space.keywords.iter().any(|k| {
        let mut rest = lower.as_str();
        while let Some(at) = rest.find(k) {
            if rest[..at].chars().next_back().is_none_or(|c| !c.is_alphanumeric()) {
                return true;
            }
            rest = &rest[at + k.len()..];
        }
        false
    })
}

pub fn for_turn(settings: &BTreeMap<String, Setting>, chosen: Option<&str>, prompt: &str) -> Option<String> {
    let mut blocks = Vec::new();
    for space in SPACES {
        let picked = chosen == Some(space.id);
        let auto = settings.get(space.id).map(|s| s.in_chats).unwrap_or(true) && matches(space, prompt);
        if picked || auto {
            let why = if picked {
                format!("the user came from the {} page", space.name)
            } else {
                "the topic matches".to_string()
            };
            blocks.push(format!(
                "Guidance for {} questions ({why}): {}",
                space.name.to_lowercase(),
                text(settings, space)
            ));
        }
    }
    (!blocks.is_empty()).then(|| blocks.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_topics_on_word_starts() {
        let settings = BTreeMap::new();
        assert!(
            for_turn(&settings, None, "What is the dividend on this stock?").is_some_and(|t| t.contains("finance"))
        );
        assert!(for_turn(&settings, None, "restock the fridge").is_none());
        assert!(for_turn(&settings, Some("patents"), "hello").is_some_and(|t| t.contains("patent")));
    }
}
