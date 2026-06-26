use novelforge_core::ids::JobId;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkflowResult {
    pub job_id: JobId,
    pub accepted_scene_count: usize,
    pub blocked_scene_count: usize,
}
