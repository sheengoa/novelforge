use novelforge_core::models::{ForgetRisk, PlotLine};

use crate::series::master_outline::{BeatType, MasterBeat};

pub struct PlotlineScheduler;

impl PlotlineScheduler {
    pub fn forget_risk_score(plotline: &PlotLine, current_chapter: u32) -> f32 {
        let gap = plotline
            .last_progressed_chapter
            .map(|chapter| current_chapter.saturating_sub(chapter))
            .unwrap_or(current_chapter);
        let base = match plotline.reader_forget_risk {
            ForgetRisk::High => 0.7,
            ForgetRisk::Medium => 0.4,
            ForgetRisk::Low => 0.15,
        };

        (base + gap as f32 * 0.05 + plotline.priority as f32 * 0.02).min(1.0)
    }
}

pub struct PacingDirector;

impl PacingDirector {
    pub fn intensity_for_beat(beat: &MasterBeat) -> f32 {
        match beat.beat_type {
            BeatType::Climax => beat.intensity.max(0.85),
            BeatType::Confrontation | BeatType::Twist => beat.intensity.max(0.6),
            BeatType::Setup | BeatType::Transition => beat.intensity.min(0.45),
            BeatType::Resolution => beat.intensity.min(0.55),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::series::master_outline::{CharacterRef, MasterBeat};
    use novelforge_core::ids::{NovelId, PlotLineId};
    use novelforge_core::models::{PlotLineKind, PlotLineStatus};

    fn plotline(risk: ForgetRisk, last_progressed_chapter: Option<u32>) -> PlotLine {
        PlotLine {
            id: PlotLineId::new(),
            novel_id: NovelId::new(),
            name: "主线".to_owned(),
            kind: PlotLineKind::Main,
            priority: 8,
            status: PlotLineStatus::Active,
            last_progressed_chapter,
            reader_forget_risk: risk,
        }
    }

    fn beat(beat_type: BeatType, intensity: f32) -> MasterBeat {
        MasterBeat {
            id: uuid::Uuid::now_v7(),
            arc_id: uuid::Uuid::now_v7(),
            beat_type,
            chapter_slot: Some(1),
            anchored: false,
            intensity,
            summary: "Beat".to_owned(),
            constraints: vec![],
            foreshadowing: vec![],
            character_refs: vec![CharacterRef::ByRole("protagonist".to_owned())],
            plotlines_advanced: vec![],
            dependencies: vec![],
            sort_order: 0,
        }
    }

    #[test]
    fn plotline_scheduler_scores_high_risk_stalled_lines_higher() {
        let high = PlotlineScheduler::forget_risk_score(&plotline(ForgetRisk::High, Some(1)), 12);
        let low = PlotlineScheduler::forget_risk_score(&plotline(ForgetRisk::Low, Some(11)), 12);

        assert!(high > low);
        assert!(high <= 1.0);
    }

    #[test]
    fn pacing_director_assigns_intensity_from_beat_type() {
        assert_eq!(
            PacingDirector::intensity_for_beat(&beat(BeatType::Climax, 0.5)),
            0.85
        );
        assert_eq!(
            PacingDirector::intensity_for_beat(&beat(BeatType::Setup, 0.9)),
            0.45
        );
    }
}
