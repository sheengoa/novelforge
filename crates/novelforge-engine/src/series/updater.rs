use crate::series::validation::DeviationRecord;

#[derive(Debug, Clone, PartialEq)]
pub struct PersistableDeviation {
    pub beat_id: uuid::Uuid,
    pub severity: String,
    pub category: String,
    pub description: String,
    pub resolution: String,
    pub fidelity_score: f32,
}

pub struct SeriesUpdater;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharacterUpdateCandidate {
    pub name: String,
    pub first_seen_chapter: u32,
    pub traits: Vec<String>,
    pub relationships: Vec<CharacterRelationshipCandidate>,
    pub evidence: Vec<String>,
    pub requires_review: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharacterRelationshipCandidate {
    pub target: String,
    pub relation: String,
    pub evidence: String,
}

impl SeriesUpdater {
    pub fn record_deviation(deviation: DeviationRecord) -> PersistableDeviation {
        PersistableDeviation {
            beat_id: deviation.beat_id,
            severity: deviation.severity,
            category: deviation.category,
            description: deviation.description,
            resolution: deviation.resolution,
            fidelity_score: deviation.fidelity_score,
        }
    }

    pub fn extract_character_update_candidates(
        chapter_number: u32,
        chapter_text: &str,
    ) -> Vec<CharacterUpdateCandidate> {
        let names = extract_character_names(chapter_text);
        names
            .iter()
            .map(|name| CharacterUpdateCandidate {
                name: name.clone(),
                first_seen_chapter: chapter_number,
                traits: extract_traits_for(name, chapter_text),
                relationships: extract_relationships_for(name, &names, chapter_text),
                evidence: extract_evidence_for(name, chapter_text),
                requires_review: true,
            })
            .collect()
    }
}

fn extract_character_names(chapter_text: &str) -> Vec<String> {
    let mut names = Vec::new();
    let trait_words = ["沉默", "冷静", "骄傲", "谨慎", "暴躁", "温和", "坚决"];
    let relation_words = ["望向", "扶住", "看向", "救下", "背叛", "质问", "保护"];

    for sentence in chapter_text.split(['。', '！', '？', '\n']) {
        for marker in trait_words {
            for (index, _) in sentence.match_indices(marker) {
                push_name_candidate(&mut names, adjacent_name_before(sentence, index));
            }
        }

        for marker in relation_words {
            for (index, _) in sentence.match_indices(marker) {
                push_name_candidate(&mut names, adjacent_name_before(sentence, index));
                push_name_candidate(
                    &mut names,
                    adjacent_name_after(sentence, index + marker.len()),
                );
            }
        }
    }

    names
}

fn push_name_candidate(names: &mut Vec<String>, candidate: Option<String>) {
    let Some(candidate) = candidate else {
        return;
    };

    if looks_like_name_token(&candidate) && !names.iter().any(|name| name == &candidate) {
        names.push(candidate);
    }
}

fn adjacent_name_before(sentence: &str, byte_index: usize) -> Option<String> {
    let prefix = &sentence[..byte_index];
    let chars = prefix.chars().collect::<Vec<_>>();
    for len in [2, 3] {
        if chars.len() >= len {
            let candidate = chars[chars.len() - len..].iter().collect::<String>();
            if candidate.chars().all(is_cjk) {
                return Some(candidate);
            }
        }
    }

    None
}

fn adjacent_name_after(sentence: &str, byte_index: usize) -> Option<String> {
    let suffix = &sentence[byte_index..];
    let chars = suffix.chars().collect::<Vec<_>>();
    for len in [2, 3] {
        if chars.len() >= len {
            let candidate = chars[..len].iter().collect::<String>();
            if candidate.chars().all(is_cjk) {
                return Some(candidate);
            }
        }
    }

    None
}

fn extract_traits_for(name: &str, chapter_text: &str) -> Vec<String> {
    let mut traits = Vec::new();
    let trait_words = ["沉默", "冷静", "骄傲", "谨慎", "暴躁", "温和", "坚决"];
    for sentence in chapter_text.split(['。', '！', '？', '\n']) {
        if !sentence.contains(name) {
            continue;
        }

        for trait_word in trait_words {
            if sentence.contains(trait_word) && !traits.iter().any(|item| item == trait_word) {
                traits.push(trait_word.to_owned());
            }
        }
    }

    traits
}

fn extract_relationships_for(
    name: &str,
    names: &[String],
    chapter_text: &str,
) -> Vec<CharacterRelationshipCandidate> {
    let relation_words = ["望向", "扶住", "看向", "救下", "背叛", "质问", "保护"];
    let mut relationships = Vec::new();

    for sentence in chapter_text.split(['。', '！', '？', '\n']) {
        if !sentence.contains(name) {
            continue;
        }

        for target in names {
            if target == name || !sentence.contains(target) {
                continue;
            }

            for relation in relation_words {
                let name_index = sentence.find(name);
                let relation_index = sentence.find(relation);
                let target_index = sentence.find(target);
                if matches!(
                    (name_index, relation_index, target_index),
                    (Some(name_index), Some(relation_index), Some(target_index))
                        if name_index < relation_index && relation_index < target_index
                ) {
                    relationships.push(CharacterRelationshipCandidate {
                        target: target.clone(),
                        relation: relation.to_owned(),
                        evidence: sentence.trim().to_owned(),
                    });
                }
            }
        }
    }

    relationships
}

fn extract_evidence_for(name: &str, chapter_text: &str) -> Vec<String> {
    chapter_text
        .split(['。', '！', '？', '\n'])
        .filter(|sentence| sentence.contains(name))
        .map(str::trim)
        .filter(|sentence| !sentence.is_empty())
        .take(3)
        .map(ToOwned::to_owned)
        .collect()
}

fn looks_like_name_token(token: &str) -> bool {
    let excluded = [
        "必须",
        "沉默",
        "冷静",
        "默地",
        "静地",
        "地望",
        "地说",
        "雷劫峰",
        "说道",
        "地说",
        "必须",
        "望向",
        "扶住",
    ];
    !excluded.contains(&token)
}

fn is_cjk(character: char) -> bool {
    ('\u{4e00}'..='\u{9fff}').contains(&character)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deviation_records_are_mapped_for_persistence() {
        let beat_id = uuid::Uuid::now_v7();
        let mapped = SeriesUpdater::record_deviation(DeviationRecord {
            beat_id,
            severity: "Major".to_owned(),
            category: "BeatMissed".to_owned(),
            description: "偏离总纲".to_owned(),
            resolution: "None".to_owned(),
            fidelity_score: 0.4,
        });

        assert_eq!(mapped.beat_id, beat_id);
        assert_eq!(mapped.category, "BeatMissed");
        assert_eq!(mapped.fidelity_score, 0.4);
    }

    #[test]
    fn extracts_character_update_candidates_from_chapter_text() {
        let candidates = SeriesUpdater::extract_character_update_candidates(
            12,
            "林越沉默地望向苏瑶。苏瑶冷静地说：必须去雷劫峰。顾青扶住林越。",
        );

        assert_eq!(candidates.len(), 3);
        assert_eq!(candidates[0].name, "林越");
        assert_eq!(candidates[0].first_seen_chapter, 12);
        assert!(candidates[0].traits.contains(&"沉默".to_owned()));
        assert_eq!(candidates[1].name, "苏瑶");
        assert!(candidates[1].traits.contains(&"冷静".to_owned()));
        assert!(candidates[0].relationships.iter().any(|relationship| {
            relationship.target == "苏瑶" && relationship.relation == "望向"
        }));
        assert!(candidates[2].relationships.iter().any(|relationship| {
            relationship.target == "林越" && relationship.relation == "扶住"
        }));
        assert!(candidates.iter().all(|candidate| candidate.requires_review));
    }
}
