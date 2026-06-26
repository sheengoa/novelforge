use novelforge_core::ids::SceneId;
use novelforge_core::models::EvidenceRef;

pub fn observe_scene(scene_id: SceneId, text: &str) -> EvidenceRef {
    EvidenceRef {
        scene_id,
        quote: text.chars().take(120).collect(),
        source_hash: format!("len:{}", text.len()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn observes_scene_with_truncated_quote_and_deterministic_hash() {
        let scene_id = SceneId::new();
        let text = "a".repeat(121);

        let evidence = observe_scene(scene_id, &text);

        assert_eq!(evidence.scene_id, scene_id);
        assert_eq!(evidence.quote, "a".repeat(120));
        assert_eq!(evidence.source_hash, "len:121");
    }
}
