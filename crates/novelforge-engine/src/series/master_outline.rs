use novelforge_core::ids::NovelId;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub enum BeatType {
    Setup,
    Confrontation,
    Climax,
    Resolution,
    Twist,
    Transition,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub enum ArcStatus {
    Locked,
    Draft,
    Outline,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub enum CharacterRef {
    ById(uuid::Uuid),
    ByRole(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Constraint {
    pub kind: String,
    pub description: String,
    pub params: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ForeshadowSpec {
    pub id: uuid::Uuid,
    pub description: String,
    pub plant_beat_id: uuid::Uuid,
    pub payoff_beat_id: Option<uuid::Uuid>,
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MasterBeat {
    pub id: uuid::Uuid,
    pub arc_id: uuid::Uuid,
    pub beat_type: BeatType,
    pub chapter_slot: Option<u32>,
    pub anchored: bool,
    pub intensity: f32,
    pub summary: String,
    pub constraints: Vec<Constraint>,
    pub foreshadowing: Vec<ForeshadowSpec>,
    pub character_refs: Vec<CharacterRef>,
    pub plotlines_advanced: Vec<uuid::Uuid>,
    pub dependencies: Vec<uuid::Uuid>,
    pub sort_order: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Arc {
    pub id: uuid::Uuid,
    pub outline_id: uuid::Uuid,
    pub index: u32,
    pub title: String,
    pub summary: String,
    pub chapter_range_start: Option<u32>,
    pub chapter_range_end: Option<u32>,
    pub status: ArcStatus,
    pub beats: Vec<MasterBeat>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MasterOutline {
    pub id: uuid::Uuid,
    pub novel_id: NovelId,
    pub branch_id: Option<uuid::Uuid>,
    pub version: u32,
    pub title: String,
    pub premise: String,
    pub ending_anchor: String,
    pub arcs: Vec<Arc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowConfig {
    pub locked: usize,
    pub drafted: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RollingWindow {
    pub locked: Vec<MasterBeat>,
    pub drafted: Vec<MasterBeat>,
    pub horizon: Vec<MasterBeat>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharacterProfile {
    pub id: uuid::Uuid,
    pub name: String,
    pub role: String,
    pub status: String,
}

pub struct CharacterCurator;

impl CharacterCurator {
    pub fn resolve_roles(
        beat: &mut MasterBeat,
        characters: &mut Vec<CharacterProfile>,
    ) -> Vec<CharacterProfile> {
        let mut created = Vec::new();
        let mut resolved_refs = Vec::with_capacity(beat.character_refs.len());

        for reference in &beat.character_refs {
            match reference {
                CharacterRef::ById(id) => resolved_refs.push(CharacterRef::ById(*id)),
                CharacterRef::ByRole(role) => {
                    let id = characters
                        .iter()
                        .find(|character| character.role == *role)
                        .map(|character| character.id)
                        .unwrap_or_else(|| {
                            let placeholder = CharacterProfile {
                                id: uuid::Uuid::now_v7(),
                                name: placeholder_name(role),
                                role: role.clone(),
                                status: "active".to_owned(),
                            };
                            let id = placeholder.id;
                            characters.push(placeholder.clone());
                            created.push(placeholder);
                            id
                        });
                    resolved_refs.push(CharacterRef::ById(id));
                }
            }
        }

        beat.character_refs = resolved_refs;
        created
    }
}

pub struct SeriesArchitect;

impl SeriesArchitect {
    pub fn compute_window_size(current_beat: &MasterBeat) -> WindowConfig {
        if matches!(current_beat.beat_type, BeatType::Climax) || current_beat.intensity >= 0.8 {
            return WindowConfig {
                locked: 3,
                drafted: 5,
            };
        }

        if matches!(current_beat.beat_type, BeatType::Setup) || current_beat.intensity <= 0.4 {
            return WindowConfig {
                locked: 5,
                drafted: 10,
            };
        }

        WindowConfig {
            locked: 4,
            drafted: 7,
        }
    }

    pub fn snapshot_window(outline: &MasterOutline, current_chapter: u32) -> RollingWindow {
        let beats = sorted_beats(outline);
        let start = beats
            .iter()
            .position(|beat| beat.chapter_slot.unwrap_or(u32::MAX) >= current_chapter)
            .unwrap_or(0);
        let config = beats
            .get(start)
            .map(Self::compute_window_size)
            .unwrap_or(WindowConfig {
                locked: 4,
                drafted: 7,
            });

        RollingWindow {
            locked: beats
                .iter()
                .skip(start)
                .take(config.locked)
                .cloned()
                .collect(),
            drafted: beats
                .iter()
                .skip(start + config.locked)
                .take(config.drafted)
                .cloned()
                .collect(),
            horizon: beats
                .iter()
                .skip(start + config.locked + config.drafted)
                .cloned()
                .collect(),
        }
    }
}

fn placeholder_name(role: &str) -> String {
    match role {
        "protagonist" => "待定主角".to_owned(),
        "mentor_figure" => "待定导师".to_owned(),
        "main_antagonist" => "待定反派".to_owned(),
        other => format!("待定{other}"),
    }
}

fn sorted_beats(outline: &MasterOutline) -> Vec<MasterBeat> {
    let mut beats = outline
        .arcs
        .iter()
        .flat_map(|arc| arc.beats.iter().cloned())
        .collect::<Vec<_>>();
    beats.sort_by_key(|beat| (beat.chapter_slot.unwrap_or(u32::MAX), beat.sort_order));
    beats
}

#[cfg(test)]
mod tests {
    use super::*;

    fn beat(chapter_slot: u32, beat_type: BeatType, intensity: f32) -> MasterBeat {
        MasterBeat {
            id: uuid::Uuid::now_v7(),
            arc_id: uuid::Uuid::now_v7(),
            beat_type,
            chapter_slot: Some(chapter_slot),
            anchored: false,
            intensity,
            summary: format!("Beat {chapter_slot}"),
            constraints: vec![],
            foreshadowing: vec![],
            character_refs: vec![CharacterRef::ByRole("protagonist".to_owned())],
            plotlines_advanced: vec![],
            dependencies: vec![],
            sort_order: chapter_slot,
        }
    }

    fn outline(beats: Vec<MasterBeat>) -> MasterOutline {
        let outline_id = uuid::Uuid::now_v7();
        MasterOutline {
            id: outline_id,
            novel_id: NovelId::new(),
            branch_id: None,
            version: 1,
            title: "九霄之巅".to_owned(),
            premise: "废柴少年踏上巅峰".to_owned(),
            ending_anchor: "站在世界之巅".to_owned(),
            arcs: vec![Arc {
                id: uuid::Uuid::now_v7(),
                outline_id,
                index: 1,
                title: "深渊觉醒".to_owned(),
                summary: "第一卷".to_owned(),
                chapter_range_start: Some(1),
                chapter_range_end: Some(20),
                status: ArcStatus::Draft,
                beats,
            }],
        }
    }

    #[test]
    fn compute_window_size_uses_spec_thresholds() {
        assert_eq!(
            SeriesArchitect::compute_window_size(&beat(1, BeatType::Setup, 0.3)),
            WindowConfig {
                locked: 5,
                drafted: 10
            }
        );
        assert_eq!(
            SeriesArchitect::compute_window_size(&beat(1, BeatType::Twist, 0.6)),
            WindowConfig {
                locked: 4,
                drafted: 7
            }
        );
        assert_eq!(
            SeriesArchitect::compute_window_size(&beat(1, BeatType::Climax, 0.9)),
            WindowConfig {
                locked: 3,
                drafted: 5
            }
        );
    }

    #[test]
    fn snapshot_window_splits_locked_drafted_and_horizon() {
        let mut beats = (1..=18)
            .map(|chapter| beat(chapter, BeatType::Twist, 0.6))
            .collect::<Vec<_>>();
        beats[7].beat_type = BeatType::Climax;
        beats[7].intensity = 0.9;
        let outline = outline(beats);

        let window = SeriesArchitect::snapshot_window(&outline, 8);

        assert_eq!(
            window
                .locked
                .iter()
                .map(|beat| beat.chapter_slot)
                .collect::<Vec<_>>(),
            vec![Some(8), Some(9), Some(10)]
        );
        assert_eq!(window.drafted.len(), 5);
        assert_eq!(
            window.horizon.first().and_then(|beat| beat.chapter_slot),
            Some(16)
        );
    }

    #[test]
    fn character_curator_resolves_roles_or_creates_placeholders() {
        let existing = CharacterProfile {
            id: uuid::Uuid::now_v7(),
            name: "林越".to_owned(),
            role: "protagonist".to_owned(),
            status: "active".to_owned(),
        };
        let mut characters = vec![existing.clone()];
        let mut beat = beat(1, BeatType::Setup, 0.3);
        beat.character_refs = vec![
            CharacterRef::ByRole("protagonist".to_owned()),
            CharacterRef::ByRole("mentor_figure".to_owned()),
        ];

        let created = CharacterCurator::resolve_roles(&mut beat, &mut characters);

        assert_eq!(created.len(), 1);
        assert_eq!(created[0].name, "待定导师");
        assert_eq!(
            beat.character_refs,
            vec![
                CharacterRef::ById(existing.id),
                CharacterRef::ById(created[0].id)
            ]
        );
        assert_eq!(characters.len(), 2);
    }
}
